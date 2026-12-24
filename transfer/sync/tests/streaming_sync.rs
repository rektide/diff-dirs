//! Slice 3 production integration tests for the unified streaming execution engine:
//! - Mixed A-missing / B-paired streaming sync in ONE walk (0 target readdir/lstat/cmp on A)
//! - Late failure + Finish vs. Cleanup separation (`was_visited == false` sibling, `0550` cleanup,
//!   secondary cleanup errors, honest `visible_completed`, `ContinueOtherLanes` vs `SoftFailFast`)
//! - Future-JW monorepo policy (`CreateIfNeeded`, 0 child stats under `.jj`/`.git`/`src`,
//!   `0550` finalization, `Comparison::Equal` -> `RenewOwned` without falsifying `Equal`)
//! - `Expand` (leaf -> dir) non-destructive replacement (failure preserves old leaf + cleans `0550` stage)
//! - `Collapse` (dir -> leaf) bounded read-only `Walker` preflight refusal & success
//! - `DirectReplace` (0 staging slots) vs `AtomicStagedReplace` (preserves old file on clone failure)
//! - Quiescent-only checkpoints (`PartsV6` pause/serialize/resume, `BusyPinnedRegion`, `drain_and_pause`,
//!   and forward-only rejection of v3/v5 versions)

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "experimental-continuation")]
use diff_dirs_transfer_sync::{
    CheckpointError, PARTS_V7_VERSION, PartsV7, PauseStatus, QuiescentSync,
};
use diff_dirs_transfer_sync::{
    CopyPolicy, CreateMode, EffectError, EffectErrorKind, EffectPolicy, FailPolicy,
    FailureDisposition, FailureSide, LanePreview, MirrorEffectPolicy, PlannedAction,
    PlannedDescent, PublicationPolicy, ReplaceMode, ScopeOptions, SelectionBuilder, StreamFaults,
    StreamLaneSpec, SyncStream, SyncStreamConfig,
};
use diff_dirs_tree_compare::{
    ChildChoice, CommitPlan, Coverage, LaneCommit, LaneOutcome, LaneSpec, Step, Walker,
    WalkerConfig,
};
use diff_dirs_tree_inspect::observation::{
    Available, DeclaredEntry, DirectoryInput, EarlyHints, EarlySidePresence, EntryView,
    NameAdmission, ObservationPolicy, ObserveAll, PolicyError, RootAdmission, RootBinding,
    ShapeDecision, ShapeInput, SidePresence, Sides, SourceObservation,
};
use diff_dirs_tree_inspect::{Comparison, ComparisonRecipe, Demand, Kind, SideDemands};

struct Scratch {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/streaming-sync");
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::tempdir_in(fs::canonicalize(&base).unwrap()).unwrap();
        let root = dir.path().join(tag);
        fs::create_dir(&root).unwrap();
        Self { _dir: dir, root }
    }

    /// Short-path tempdir scratch for Unix-domain socket tests so `UnixListener::bind`
    /// stays well under Linux's 108-byte `SUN_LEN` even in deep checkouts or unpacked crates.
    #[cfg(unix)]
    fn new_socket(tag: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix(&format!("dd-{tag}-"))
            .tempdir()
            .unwrap();
        let root = dir.path().to_path_buf();
        Self { _dir: dir, root }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
}

fn write_file(path: impl AsRef<Path>, bytes: &[u8]) {
    let p = path.as_ref();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(p, bytes).unwrap();
}

#[cfg(unix)]
fn set_mode(path: impl AsRef<Path>, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
fn get_mode(path: impl AsRef<Path>) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn assert_no_stage_artifacts(dir: &Path) {
    if !dir.exists() {
        return;
    }
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let bytes = name.as_encoded_bytes();
        assert!(
            !bytes.starts_with(b".diff-dirs-"),
            "leaked staging artifact {:?}",
            entry.path()
        );
        if entry.file_type().unwrap().is_dir() {
            assert_no_stage_artifacts(&entry.path());
        }
    }
}

/// 1. Mixed A-missing / B-paired streaming sync in ONE walk.
#[cfg(unix)]
#[test]
fn mixed_absent_writer_and_paired_reader_share_one_walk() {
    use std::os::unix::fs::symlink;

    let s = Scratch::new("mixed-one-walk");
    let donor = s.path("donor");
    let target_a = s.path("target_a"); // does NOT exist yet!
    let target_b = s.path("target_b"); // existing paired dir

    fs::create_dir(&donor).unwrap();
    write_file(donor.join("a"), b"hello-a");
    set_mode(donor.join("a"), 0o640);
    fs::create_dir(donor.join("empty")).unwrap();
    set_mode(donor.join("empty"), 0o710);
    fs::create_dir(donor.join("sub")).unwrap();
    write_file(donor.join("sub/nested.txt"), b"nested");
    symlink("a", donor.join("link")).unwrap();

    // Paired target B has `a` (different), `empty/`, `sub/nested.txt` (equal-ish), and extra `b_only`.
    fs::create_dir(&target_b).unwrap();
    write_file(target_b.join("a"), b"different-b");
    fs::create_dir(target_b.join("empty")).unwrap();
    fs::create_dir(target_b.join("sub")).unwrap();
    write_file(target_b.join("sub/nested.txt"), b"nested-b-diff");
    write_file(target_b.join("b_only"), b"untouched");

    let stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
            StreamLaneSpec::read_only(&target_b),
        ],
        SyncStreamConfig {
            retain_finished_paths: true,
            ..SyncStreamConfig::default()
        },
    )
    .unwrap();

    let report = stream.run_to_completion().unwrap();

    // Peak live batches <= 1 and ZERO queued future prepared batches!
    assert_eq!(report.peak_queued_prepared, 0);
    assert_eq!(report.metrics.active_live_batches, 0);
    assert!(report.metrics.peak_live_batches <= 1);
    assert_eq!(report.metrics.queued_prepared_batches, 0);
    assert_eq!(report.metrics.peak_queued_prepared_batches, 0);

    // Donor listed ONCE per directory (`""`, `empty`, `sub` = 3)!
    assert_eq!(report.metrics.observation.donor_listings, 3);
    assert_eq!(report.metrics.observation.donor_link_acquisitions, 1);

    // Source-only lane A: ZERO target readdir, ZERO target lstat, ZERO comparisons!
    let lane_a_obs = report.metrics.observation.lanes[0];
    assert_eq!(
        lane_a_obs.target_listings, 0,
        "lane A must perform 0 target readdir"
    );
    assert_eq!(
        lane_a_obs.target_metadata_acquisitions, 0,
        "lane A must perform 0 target lstat"
    );
    assert_eq!(
        lane_a_obs.comparisons_evaluated, 0,
        "lane A must perform 0 leaf comparisons"
    );

    // Verify lane A created exact tree (`a (0640)`, `empty/ (0710)`, `link -> a`, `sub/nested.txt`) with 0 staging slots!
    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target_a.join("a")).unwrap(), b"hello-a");
    assert_eq!(get_mode(target_a.join("a")), 0o640);
    assert!(target_a.join("empty").is_dir());
    assert_eq!(get_mode(target_a.join("empty")), 0o710);
    assert_eq!(
        fs::read_link(target_a.join("link")).unwrap(),
        Path::new("a")
    );
    assert_eq!(
        fs::read(target_a.join("sub/nested.txt")).unwrap(),
        b"nested"
    );
    assert_eq!(report.lanes[0].accounting.staging_slots_created, 0);
    assert_no_stage_artifacts(&target_a);

    // Verify lane B folded read-only counts and left target_b completely untouched!
    assert_eq!(report.lanes[1].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target_b.join("a")).unwrap(), b"different-b");
    assert_eq!(fs::read(target_b.join("b_only")).unwrap(), b"untouched");
    assert_eq!(report.lanes[1].read_only_counts.dirs_finished, 3);
    assert!(report.lanes[1].finishes.contains(&PathBuf::from("empty")));
    assert_eq!(report.lanes[1].read_only_counts.target_only, 1);
    assert_eq!(report.lanes[1].read_only_counts.source_only, 1); // `link`
}

/// 2. Late failure + Finish vs. Cleanup separation (`ContinueOtherLanes` vs `SoftFailFast`).
#[cfg(unix)]
#[test]
fn late_failure_cleanup_separation_continue_and_soft_fail_fast() {
    for fail_policy in [FailPolicy::ContinueOtherLanes, FailPolicy::SoftFailFast] {
        let s = Scratch::new(if fail_policy == FailPolicy::ContinueOtherLanes {
            "late-fail-continue"
        } else {
            "late-fail-fast"
        });
        let donor = s.path("donor");
        let target_a = s.path("target_a");
        let target_b = s.path("target_b");

        fs::create_dir(&donor).unwrap();
        // `new/` has `a` (written) and `b_boom` (injected failure), plus `z_pending/` (pre-opened sibling!).
        write_file(donor.join("new/a"), b"written-before-failure");
        write_file(donor.join("new/b_boom"), b"triggers-failure");
        write_file(donor.join("z_pending/file"), b"never-entered");
        // Also put a read-only `0550` dir under `new/` to test permission restoration on cleanup.
        fs::create_dir(donor.join("new/0_ro")).unwrap();
        write_file(donor.join("new/0_ro/inner"), b"inner");
        set_mode(donor.join("new/0_ro"), 0o550);

        fs::create_dir(&target_a).unwrap();
        fs::create_dir(&target_b).unwrap();

        let faults_a = StreamFaults::new();
        faults_a.inject_write_error("new/b_boom", "injected late write failure");
        faults_a.inject_cleanup_error("new", "injected secondary cleanup error");

        let opts_a = ScopeOptions {
            copy_policy: CopyPolicy::Copy,
            faults: faults_a,
            ..ScopeOptions::default()
        };

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(&target_a, opts_a),
                StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
            ],
            SyncStreamConfig {
                walker: WalkerConfig::default(),
                fail_policy,
                retain_finished_paths: false,
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        // Restore donor `0550` mode so TempDir drops cleanly.
        set_mode(donor.join("new/0_ro"), 0o755);
        if target_a.join("new/0_ro").exists() {
            set_mode(target_a.join("new/0_ro"), 0o755);
        }
        if target_b.join("new/0_ro").exists() {
            set_mode(target_b.join("new/0_ro"), 0o755);
        }

        // Lane A MUST receive 0 `Finish`es (never manufactured a Finish for `new/` or `""`)!
        assert!(
            report.lanes[0].finishes.is_empty(),
            "lane A must receive 0 Finishes on late failure, got {:?}",
            report.lanes[0].finishes
        );

        // Lane A MUST unwind postorder via Cleanup INCLUDING pre-opened unvisited sibling `z_pending`!
        assert!(
            report.lanes[0]
                .cleanups
                .iter()
                .any(|c| c.relative == Path::new("z_pending") && !c.was_visited),
            "expected Cleanup with was_visited=false for pre-opened sibling z_pending, got {:?}",
            report.lanes[0].cleanups
        );
        assert!(
            report.lanes[0]
                .cleanups
                .iter()
                .any(|c| c.relative == Path::new("new") && c.was_visited),
            "expected Cleanup for visited new/, got {:?}",
            report.lanes[0].cleanups
        );
        assert!(
            report.lanes[0]
                .cleanups
                .last()
                .is_some_and(|c| c.relative == Path::new("")),
            "root cleanup must be last in postorder, got {:?}",
            report.lanes[0].cleanups
        );

        // Lane A MUST preserve primary + secondary cleanup error AND honest visible_completed > 0!
        match &report.lanes[0].outcome {
            LaneOutcome::Failed {
                primary,
                secondary_cleanup,
                visible_completed,
            } => {
                assert!(
                    primary.message.contains("injected late write failure"),
                    "primary: {primary}"
                );
                assert_eq!(
                    secondary_cleanup.len(),
                    1,
                    "must preserve secondary cleanup error"
                );
                assert!(
                    secondary_cleanup[0]
                        .message
                        .contains("injected secondary cleanup error")
                );
                // Visible completed includes `new/`, `z_pending/`, `new/0_ro/`, `new/a`!
                assert!(
                    *visible_completed >= 2,
                    "expected honest visible_completed > 0, got {visible_completed}"
                );
            }
            other => panic!("expected lane A Failed, got {other:?}"),
        }

        // Lane B behavior depends cleanly on `FailPolicy`!
        match fail_policy {
            FailPolicy::ContinueOtherLanes => {
                assert_eq!(report.lanes[1].outcome, LaneOutcome::Completed);
                assert_eq!(
                    fs::read(target_b.join("new/b_boom")).unwrap(),
                    b"triggers-failure"
                );
                assert_eq!(
                    fs::read(target_b.join("z_pending/file")).unwrap(),
                    b"never-entered"
                );
            }
            FailPolicy::SoftFailFast => {
                assert!(
                    matches!(report.lanes[1].outcome, LaneOutcome::Failed { .. }),
                    "SoftFailFast must abort peer lane B cleanly, got {:?}",
                    report.lanes[1].outcome
                );
                assert!(
                    !report.lanes[1].cleanups.is_empty(),
                    "lane B must unwind via Cleanup"
                );
            }
        }
    }
}

/// 3. Future-JW monorepo streaming sync:
/// - Zero child stats under `.jj` / `.git` / `src` / `packages/empty_pkg/README.md`
/// - `packages/empty_pkg` never created (`CreateIfNeeded`)
/// - `packages/app` materialized lazily on `packages/app/node_modules`
/// - `0550` interior finalized properly
/// - `cache/unchanged.bin` observed `Comparison::Equal` yet lowered to `RenewOwned`!
#[cfg(unix)]
#[test]
fn future_jw_monorepo_streaming_sync() {
    use std::os::unix::fs::MetadataExt;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum JwRegion {
        Search,
        SelectedMirror,
    }

    struct JwObsPolicy;
    impl ObservationPolicy for JwObsPolicy {
        type Context = JwRegion;

        fn bind_root(
            &self,
            _root: RootBinding<'_>,
        ) -> Result<RootAdmission<JwRegion>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: JwRegion::Search,
                sides: Sides::BOTH,
            })
        }

        fn names(
            &self,
            ctx: &JwRegion,
            parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            // Prune VCS & tracked source subtrees BEFORE any lstat!
            if name == ".jj" || name == ".git" || (parent.as_os_str().is_empty() && name == "src") {
                return NameAdmission::Prune;
            }
            if *ctx == JwRegion::Search && name == "README.md" {
                return NameAdmission::Prune;
            }
            NameAdmission::Observe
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

            let demands = SideDemands {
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
            };

            let mut decision = ShapeDecision::compare(ComparisonRecipe::stat_key(), demands);
            if src_dir {
                let next_ctx = if input.name == "node_modules"
                    || input.name == "cache"
                    || *ctx == JwRegion::SelectedMirror
                {
                    JwRegion::SelectedMirror
                } else {
                    JwRegion::Search
                };
                decision = decision.with_descent(
                    Sides {
                        source: true,
                        target: tgt_dir,
                    },
                    next_ctx,
                );
            }
            Ok(decision)
        }
    }

    struct JwEffectPolicy {
        observed_equal_on_cache: Arc<AtomicUsize>,
    }

    impl EffectPolicy<JwRegion> for JwEffectPolicy {
        fn select(&self, builder: &mut SelectionBuilder<'_, JwRegion>) -> Result<(), EffectError> {
            let ctx = *builder.context();
            for idx in 0..builder.len() {
                let summary = builder.entry_summary(idx);
                if summary.omitted {
                    continue;
                }
                let child_ctx = builder
                    .default_descent(idx)
                    .map(|d| d.context)
                    .unwrap_or(ctx);

                match (ctx, summary.source_kind, summary.target_kind) {
                    (
                        JwRegion::Search,
                        SourceObservation::Observed(Available::Present(Kind::Directory)),
                        Available::Absent,
                    ) if child_ctx == JwRegion::Search => {
                        builder.create_if_needed(idx, child_ctx)?;
                    }
                    (
                        _,
                        SourceObservation::Observed(Available::Present(Kind::Directory)),
                        Available::Absent,
                    ) => {
                        builder.create_dir(idx, CreateMode::VisibleDirect, child_ctx)?;
                    }
                    (
                        _,
                        SourceObservation::Observed(Available::Present(Kind::Directory)),
                        Available::Present(Kind::Directory),
                    ) => {
                        builder.keep_dir(idx, child_ctx, None)?;
                    }
                    (
                        JwRegion::SelectedMirror,
                        SourceObservation::Observed(Available::Present(Kind::File)),
                        Available::Absent,
                    ) => {
                        builder.create_leaf(idx)?;
                    }
                    (
                        JwRegion::SelectedMirror,
                        SourceObservation::Observed(Available::Present(Kind::File)),
                        Available::Present(Kind::File),
                    ) => {
                        if summary.comparison == Comparison::Equal {
                            // Explicitly verify neutral `Comparison::Equal` is NOT falsified,
                            // yet lowered to `RenewOwned`!
                            if builder.entry(idx).rel == Path::new("cache/unchanged.bin") {
                                self.observed_equal_on_cache.fetch_add(1, Ordering::Relaxed);
                            }
                            builder.renew_owned(
                                idx,
                                ReplaceMode::DirectReplace,
                                "extent_not_shared",
                            )?;
                        } else {
                            builder.replace_leaf(idx, ReplaceMode::DirectReplace)?;
                        }
                    }
                    _ => builder.keep(idx)?,
                }
            }
            Ok(())
        }
    }

    let s = Scratch::new("future-jw");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();

    // Pruned subtrees (must incur ZERO child stats!)
    write_file(donor.join(".jj/repo/store/big"), b"jj");
    write_file(donor.join(".git/objects/aa/bb"), b"git");
    write_file(donor.join("src/main.rs"), b"fn main() {}");
    write_file(donor.join("src/lib.rs"), b"pub fn x() {}");
    write_file(donor.join("packages/empty_pkg/README.md"), b"readme");

    // Selected mirror under lazy ancestor `packages/app` with `0550` interior
    write_file(
        donor.join("packages/app/node_modules/pkg/ro/index.js"),
        b"module.exports = 1;",
    );
    set_mode(donor.join("packages/app/node_modules/pkg/ro"), 0o550);

    // Paired `cache/unchanged.bin` with identical bytes AND identical mtime (`Comparison::Equal`!)
    write_file(donor.join("cache/unchanged.bin"), b"identical-cached-bytes");
    write_file(
        target.join("cache/unchanged.bin"),
        b"identical-cached-bytes",
    );
    let donor_mtime = fs::metadata(donor.join("cache/unchanged.bin"))
        .unwrap()
        .modified()
        .unwrap();
    fs::File::options()
        .write(true)
        .open(target.join("cache/unchanged.bin"))
        .unwrap()
        .set_modified(donor_mtime)
        .unwrap();
    let old_cache_ino = fs::metadata(target.join("cache/unchanged.bin"))
        .unwrap()
        .ino();

    let equal_hits = Arc::new(AtomicUsize::new(0));
    let stream = SyncStream::bind(
        JwObsPolicy,
        JwEffectPolicy {
            observed_equal_on_cache: Arc::clone(&equal_hits),
        },
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();

    let report = stream.run_to_completion().unwrap();

    // Restore `0550` dirs before assertions so TempDir drops cleanly even if an assert fails.
    let ro_target_mode = get_mode(target.join("packages/app/node_modules/pkg/ro"));
    set_mode(donor.join("packages/app/node_modules/pkg/ro"), 0o755);
    set_mode(target.join("packages/app/node_modules/pkg/ro"), 0o755);

    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(report.peak_queued_prepared, 0);
    assert!(report.metrics.peak_live_batches <= 1);

    // `packages/empty_pkg` MUST NEVER be created (`CreateIfNeeded`)!
    assert!(!target.join("packages/empty_pkg").exists());
    // `packages/app` materialized lazily on `packages/app/node_modules`!
    assert_eq!(
        fs::read(target.join("packages/app/node_modules/pkg/ro/index.js")).unwrap(),
        b"module.exports = 1;"
    );
    // `0550` interior finalized properly on postorder `Step::Finish`!
    assert_eq!(ro_target_mode, 0o550);

    // `cache/unchanged.bin` stayed `Comparison::Equal` yet lowered to `RenewOwned` (fresh inode)!
    assert_eq!(
        equal_hits.load(Ordering::Relaxed),
        1,
        "cache/unchanged.bin must stay Comparison::Equal"
    );
    assert_eq!(report.lanes[0].accounting.renewed_owned, 1);
    let new_cache_ino = fs::metadata(target.join("cache/unchanged.bin"))
        .unwrap()
        .ino();
    assert_ne!(
        old_cache_ino, new_cache_ino,
        "RenewOwned must install a fresh inode"
    );

    // Zero child stats under `.jj`, `.git`, `src`, `packages/empty_pkg/README.md`:
    // Donor listings: `""`, `cache`, `packages`, `packages/app`, `packages/app/node_modules`,
    // `packages/app/node_modules/pkg`, `packages/app/node_modules/pkg/ro`, `packages/empty_pkg` = 8
    // (NEVER listed `.jj`, `.git`, `src`!).
    assert_eq!(report.metrics.observation.donor_listings, 8);
    // Donor metadata acquisitions: ONLY non-pruned entries:
    // `cache`, `packages`, `cache/unchanged.bin`, `packages/app`, `packages/empty_pkg`,
    // `packages/app/node_modules`, `packages/app/node_modules/pkg`,
    // `packages/app/node_modules/pkg/ro`, `packages/app/node_modules/pkg/ro/index.js` = 9!
    assert_eq!(report.metrics.observation.donor_metadata_acquisitions, 9);
}

/// 4. `Expand` (leaf -> dir) non-destructive replacement: failure preserves old leaf & cleans `0550` stage;
///    success replaces leaf atomically with finalized directory.
#[cfg(unix)]
#[test]
fn expand_leaf_to_dir_is_nondestructive_on_mid_descent_failure_and_succeeds_cleanly() {
    let s = Scratch::new("expand");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();

    write_file(donor.join("foo/0_ro/inner"), b"inside-0550");
    set_mode(donor.join("foo/0_ro"), 0o550);
    write_file(donor.join("foo/x"), b"file-x");
    write_file(donor.join("foo/y"), b"file-y");
    write_file(target.join("foo"), b"original-target-leaf");

    // Pass 1: inject write failure on `foo/y` AFTER `foo/0_ro` (finalized `0550`!) and `foo/x` wrote.
    let faults = StreamFaults::new();
    faults.inject_write_error("foo/y", "injected mid-expand failure");
    let opts = ScopeOptions {
        copy_policy: CopyPolicy::Copy,
        faults,
        ..ScopeOptions::default()
    };

    let stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, opts)],
        SyncStreamConfig::default(),
    )
    .unwrap();
    let failed_report = stream.run_to_completion().unwrap();

    match &failed_report.lanes[0].outcome {
        LaneOutcome::Failed {
            primary,
            visible_completed,
            ..
        } => {
            assert!(primary.message.contains("injected mid-expand failure"));
            assert_eq!(
                *visible_completed, 0,
                "unpublished ExpandStage must report 0 visible_completed"
            );
        }
        other => panic!("expected Failed on mid-expand error, got {other:?}"),
    }
    // Old target file `foo` MUST still be intact and ALL stage dirs cleaned up (even with `0550` interior)!
    assert!(target.join("foo").is_file());
    assert_eq!(
        fs::read(target.join("foo")).unwrap(),
        b"original-target-leaf"
    );
    assert_no_stage_artifacts(&target);

    // Pass 2: clean run without fault -> `foo` expands to full directory with `0550` interior!
    let stream_ok = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();
    let ok_report = stream_ok.run_to_completion().unwrap();

    let ro_mode = get_mode(target.join("foo/0_ro"));
    set_mode(donor.join("foo/0_ro"), 0o755);
    set_mode(target.join("foo/0_ro"), 0o755);

    assert_eq!(ok_report.lanes[0].outcome, LaneOutcome::Completed);
    assert!(target.join("foo").is_dir());
    assert_eq!(ro_mode, 0o550);
    assert_eq!(fs::read(target.join("foo/x")).unwrap(), b"file-x");
    assert_eq!(fs::read(target.join("foo/y")).unwrap(), b"file-y");
    assert_eq!(
        fs::read(target.join("foo/0_ro/inner")).unwrap(),
        b"inside-0550"
    );
    assert_no_stage_artifacts(&target);
}

/// 5. `Collapse` (dir -> leaf) bounded read-only `Walker` preflight refusal & success.
#[cfg(unix)]
#[test]
fn collapse_dir_to_leaf_preflight_refuses_before_any_deletion_and_succeeds_when_unprotected() {
    struct PreserveKeepEffect {
        protect_keep: bool,
        inner: MirrorEffectPolicy,
    }

    impl EffectPolicy<()> for PreserveKeepEffect {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            self.inner.select(builder)
        }

        fn check_collapse_descendant(
            &self,
            _lane: usize,
            _ctx: &(),
            logical_rel: &Path,
            entry: EntryView<'_>,
        ) -> Result<(), EffectError> {
            if self.protect_keep && entry.name == "keep" {
                return Err(EffectError::refused(
                    "preserve_keep",
                    logical_rel,
                    "descendant bar/keep is protected",
                ));
            }
            Ok(())
        }
    }

    let s = Scratch::new("collapse");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();

    write_file(donor.join("bar"), b"replacement-leaf");
    write_file(target.join("bar/drop"), b"would-be-deleted");
    write_file(target.join("bar/keep"), b"protected-descendant");
    set_mode(target.join("bar"), 0o555);

    // Subcase A: `bar/keep` is protected -> read-only preflight MUST refuse BEFORE deleting `bar/drop`
    // or changing `bar`'s permissions!
    let refused_stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        PreserveKeepEffect {
            protect_keep: true,
            inner: MirrorEffectPolicy::default(),
        },
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();
    let refused = refused_stream.run_to_completion().unwrap();

    assert!(matches!(
        refused.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    assert!(target.join("bar").is_dir());
    assert_eq!(
        get_mode(target.join("bar")),
        0o555,
        "preflight must not chmod target dir"
    );
    assert_eq!(
        fs::read(target.join("bar/drop")).unwrap(),
        b"would-be-deleted",
        "bar/drop must survive untouched"
    );
    assert_eq!(
        fs::read(target.join("bar/keep")).unwrap(),
        b"protected-descendant",
        "bar/keep must survive untouched"
    );

    // Subcase B: nothing protected -> preflight passes, `bar/` (even `0555`!) removed bottom-up,
    // and replacement leaf `bar` installed cleanly!
    let allowed_stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        PreserveKeepEffect {
            protect_keep: false,
            inner: MirrorEffectPolicy::default(),
        },
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();
    let allowed = allowed_stream.run_to_completion().unwrap();

    assert_eq!(allowed.lanes[0].outcome, LaneOutcome::Completed);
    assert!(target.join("bar").is_file());
    assert_eq!(fs::read(target.join("bar")).unwrap(), b"replacement-leaf");
    assert_eq!(allowed.lanes[0].accounting.progress.files_removed, 2);
    assert_eq!(allowed.lanes[0].accounting.progress.directories_removed, 1);
    assert_eq!(allowed.lanes[0].accounting.progress.files_copied, 1);
    assert_no_stage_artifacts(&target);
}

/// 6. `DirectReplace` (0 staging slots) vs `AtomicStagedReplace` (preserves old file on clone failure).
#[test]
fn direct_replace_vs_atomic_staged_replace() {
    let s = Scratch::new("replace-modes");
    let donor = s.path("donor");
    let target_direct = s.path("target_direct");
    let target_atomic = s.path("target_atomic");
    let target_atomic_fail = s.path("target_atomic_fail");

    write_file(donor.join("data.bin"), b"new-updated-payload");
    write_file(target_direct.join("data.bin"), b"old");
    write_file(target_atomic.join("data.bin"), b"old");
    write_file(
        target_atomic_fail.join("data.bin"),
        b"must-survive-clone-failure",
    );

    // 1. DirectReplace: succeeds with ZERO staging slots!
    let direct = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_direct,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(direct.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(target_direct.join("data.bin")).unwrap(),
        b"new-updated-payload"
    );
    assert_eq!(
        direct.lanes[0].accounting.staging_slots_created, 0,
        "DirectReplace must create 0 staging slots"
    );
    assert_no_stage_artifacts(&target_direct);

    // 2. AtomicStagedReplace (success): succeeds via sibling stage slot + rename.
    let atomic_ok = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::AtomicStagedReplace),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_atomic,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(atomic_ok.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(target_atomic.join("data.bin")).unwrap(),
        b"new-updated-payload"
    );
    assert_eq!(atomic_ok.lanes[0].accounting.staging_slots_created, 1);
    assert_no_stage_artifacts(&target_atomic);

    // 3. AtomicStagedReplace (injected clone failure): preserves old file untouched & cleans stage!
    let faults = StreamFaults::new();
    faults.inject_clone_error("data.bin", "injected EXDEV clone error");
    let atomic_fail = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::AtomicStagedReplace),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_atomic_fail,
            ScopeOptions {
                copy_policy: CopyPolicy::Copy,
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        atomic_fail.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    assert_eq!(
        fs::read(target_atomic_fail.join("data.bin")).unwrap(),
        b"must-survive-clone-failure",
        "AtomicStagedReplace must preserve old file untouched on clone failure"
    );
    assert_no_stage_artifacts(&target_atomic_fail);
}

/// 7. Quiescent-only checkpoints (`PartsV6`):
/// - Pause at quiescent paired boundary -> JSON serialize -> resume in fresh `Walker` -> identical result
/// - Hard `pause()` inside a pinned region (`CreateDir` / `ExpandStage`) -> `BusyPinnedRegion` (0 extra writes)
/// - `drain_and_pause()` settles pinned region to its closing `Finish` -> valid resumable `PartsV6`
/// - Unsupported versions (`version = 3` / `5`) rejected cleanly (zero migration code!).
#[cfg(feature = "experimental-continuation")]
#[test]
fn quiescent_checkpoints_v6_pause_drain_resume_and_version_rejection() {
    let s = Scratch::new("quiescent-v6");
    let donor = s.path("donor");
    let target_uninterrupted = s.path("target_uninterrupted");
    let target_resumed = s.path("target_resumed");

    // Paired root with paired `a_paired/`, paired `b_paired/` (containing Expand `b_paired/exp`!), and paired `c_paired/`.
    write_file(donor.join("root.txt"), b"root");
    write_file(donor.join("a_paired/one.txt"), b"one");
    write_file(donor.join("b_paired/exp/x.txt"), b"expanded-x");
    write_file(donor.join("b_paired/exp/y.txt"), b"expanded-y");
    write_file(donor.join("c_paired/two.txt"), b"two");

    for tgt in [&target_uninterrupted, &target_resumed] {
        fs::create_dir_all(tgt.join("a_paired")).unwrap();
        fs::create_dir_all(tgt.join("b_paired")).unwrap();
        write_file(tgt.join("b_paired/exp"), b"old-leaf-to-expand");
        fs::create_dir_all(tgt.join("c_paired")).unwrap();
    }

    // Reference uninterrupted run.
    let reference = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_uninterrupted,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(reference.lanes[0].outcome, LaneOutcome::Completed);

    // Resumable run using `QuiescentSync`.
    let mut qsync = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_resumed,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Step 1: Root `""` GroupVisit commits paired children `[a_paired, b_paired, c_paired]`.
    // Every open frame & pending child is paired `Visible` -> quiescent!
    assert!(qsync.step_once().unwrap());
    assert!(!qsync.is_pinned(), "paired children must be quiescent");
    let parts_after_root = match qsync.pause().unwrap() {
        PauseStatus::Paused(p) => p,
        PauseStatus::BusyPinnedRegion => panic!("expected quiescent pause after root"),
    };
    assert_eq!(parts_after_root.version, PARTS_V7_VERSION);
    assert_eq!(PARTS_V7_VERSION, 7);

    // Reject unsupported legacy versions (v3, v5, v6) and future v8 cleanly — ZERO migration code!
    for bad_ver in [3u32, 5u32, 6u32, 8u32] {
        let mut bad = parts_after_root.clone();
        bad.version = bad_ver;
        let err = QuiescentSync::resume(
            bad,
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            WalkerConfig::default(),
        )
        .err()
        .expect("must reject non-v7 version");
        assert!(
            matches!(err, CheckpointError::UnsupportedVersion { found, expected: 7 } if found == bad_ver),
            "expected UnsupportedVersion({bad_ver}), got {err:?}"
        );
    }

    // Round-trip `PartsV7` through JSON and resume in a brand-new `Walker`!
    let json = serde_json::to_string(&parts_after_root).unwrap();
    let decoded: PartsV7<()> = serde_json::from_str(&json).unwrap();
    let mut qsync = QuiescentSync::resume(
        decoded,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap();

    // Advance until we enter `b_paired/` and open the `ExpandStage` for `b_paired/exp` (a pinned region!).
    while !qsync.is_pinned() {
        assert!(
            qsync.step_once().unwrap(),
            "must reach pinned ExpandStage inside b_paired"
        );
    }

    // Hard `pause()` inside pinned region MUST return `BusyPinnedRegion` with ZERO extra writes!
    assert!(
        !target_resumed.join("b_paired/exp").is_dir(),
        "ExpandStage not yet published"
    );
    assert_eq!(qsync.pause().unwrap(), PauseStatus::BusyPinnedRegion);
    assert!(
        !target_resumed.join("b_paired/exp").is_dir(),
        "hard pause must do 0 extra writes"
    );
    assert!(
        !target_resumed.join("c_paired/two.txt").exists(),
        "c_paired not yet entered"
    );

    // `drain_and_pause()` settles the pinned `ExpandStage` through its closing `Step::Finish`,
    // publishing `b_paired/exp`, and pauses BEFORE `c_paired`!
    let drained_parts = qsync.drain_and_pause().unwrap();
    assert_eq!(drained_parts.version, PARTS_V7_VERSION);
    assert!(
        target_resumed.join("b_paired/exp").is_dir(),
        "drain_and_pause must settle ExpandStage"
    );
    assert_eq!(
        fs::read(target_resumed.join("b_paired/exp/x.txt")).unwrap(),
        b"expanded-x"
    );
    assert!(
        !target_resumed.join("c_paired/two.txt").exists(),
        "must stop at quiescent boundary before c_paired"
    );

    // Serialize & resume again in a fresh `Walker` to finish `c_paired`!
    let json2 = serde_json::to_string(&drained_parts).unwrap();
    let decoded2: PartsV7<()> = serde_json::from_str(&json2).unwrap();
    let final_report = QuiescentSync::resume(
        decoded2,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(final_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target_resumed.join("root.txt")).unwrap(), b"root");
    assert_eq!(
        fs::read(target_resumed.join("a_paired/one.txt")).unwrap(),
        b"one"
    );
    assert_eq!(
        fs::read(target_resumed.join("b_paired/exp/y.txt")).unwrap(),
        b"expanded-y"
    );
    assert_eq!(
        fs::read(target_resumed.join("c_paired/two.txt")).unwrap(),
        b"two"
    );
    assert_no_stage_artifacts(&target_resumed);

    // Completed Progress matches the uninterrupted reference run identically!
    assert_eq!(
        final_report.lanes[0].accounting.progress, reference.lanes[0].accounting.progress,
        "resumed run progress must match uninterrupted run identically"
    );
}

/// 8. Hard `pause()` returns `BusyPinnedRegion` inside BOTH `CreateDir` and `CreateIfNeeded`
///    pinned regions, and `drain_and_pause()` settles them cleanly before emitting `PartsV6`.
#[cfg(feature = "experimental-continuation")]
#[test]
fn quiescent_pause_busy_inside_create_dir_and_create_if_needed() {
    let s = Scratch::new("quiescent-pinned-kinds");
    let donor = s.path("donor");
    let target = s.path("target");

    write_file(donor.join("a_create/file.txt"), b"created-subtree");
    write_file(donor.join("b_paired/keep.txt"), b"paired-after-create");
    fs::create_dir_all(target.join("b_paired")).unwrap();

    let mut qsync = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // After root `GroupVisit`, `a_create` is queued lazily as an inert `PendingWriter(CreateDir)`:
    // 0 directories created on disk yet, and quiescent!
    assert!(qsync.step_once().unwrap());
    assert!(
        !qsync.is_pinned(),
        "inert unentered CreateDir must not pin before entry"
    );
    assert!(
        !target.join("a_create").exists(),
        "lazy child opening must not mkdir before entry"
    );

    // Step 2: entering `a_create` materializes `VisibleDirect` (`a_create` + `file.txt`),
    // awaiting its postorder `Step::Finish` -> NOW pinned!
    assert!(qsync.step_once().unwrap());
    assert!(
        qsync.is_pinned(),
        "entered unfinalized CreateDir must be a pinned region"
    );
    assert_eq!(qsync.pause().unwrap(), PauseStatus::BusyPinnedRegion);
    assert!(
        !target.join("b_paired/keep.txt").exists(),
        "hard pause must do 0 extra writes"
    );

    // `drain_and_pause()` settles `a_create` through its `Step::Finish`, leaving only paired `b_paired`!
    let drained = qsync.drain_and_pause().unwrap();
    assert_eq!(drained.version, PARTS_V7_VERSION);
    assert_eq!(
        fs::read(target.join("a_create/file.txt")).unwrap(),
        b"created-subtree"
    );
    assert!(
        !target.join("b_paired/keep.txt").exists(),
        "must stop before paired b_paired"
    );

    let resumed = QuiescentSync::resume(
        drained,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(resumed.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(target.join("b_paired/keep.txt")).unwrap(),
        b"paired-after-create"
    );
}

/// 9. `VisibleDirect` creates normal owner-writable dirs directly without `0700` chmod churn,
///    and only defers chmod to postorder `Step::Finish` for genuinely read-only donor dirs (`0550`).
#[cfg(unix)]
#[test]
fn visible_direct_avoids_0700_chmod_churn_on_normal_dirs_and_finalizes_0550() {
    let s = Scratch::new("visible-direct-modes");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();

    fs::create_dir(donor.join("normal_700")).unwrap();
    set_mode(donor.join("normal_700"), 0o700);
    write_file(donor.join("normal_700/a"), b"a");

    fs::create_dir(donor.join("readonly_550")).unwrap();
    write_file(donor.join("readonly_550/b"), b"b");
    set_mode(donor.join("readonly_550"), 0o550);

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let mode_700 = get_mode(target.join("normal_700"));
    let mode_550 = get_mode(target.join("readonly_550"));
    set_mode(donor.join("readonly_550"), 0o755);
    set_mode(target.join("readonly_550"), 0o755);

    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(mode_700, 0o700);
    assert_eq!(mode_550, 0o550);
    assert_eq!(fs::read(target.join("normal_700/a")).unwrap(), b"a");
    assert_eq!(fs::read(target.join("readonly_550/b")).unwrap(), b"b");
    // Only `readonly_550` needed its deferred postorder `chmod(0o550)` (normal_700 had ZERO chmods!).
    assert_eq!(
        report.lanes[0]
            .accounting
            .progress
            .directory_permissions_set,
        1,
        "only genuinely read-only 0550 dir should require deferred postorder chmod"
    );
}

/// 10. `Collapse` preflight also refuses when `ObservationPolicy::names()` prunes a descendant.
#[test]
fn collapse_preflight_refuses_when_observation_policy_prunes_target_descendant() {
    struct PruneKeepObs;
    impl ObservationPolicy for PruneKeepObs {
        type Context = ();

        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides {
                    source: root.source_kind == Some(Kind::Directory),
                    target: root.target_kind == Some(Kind::Directory),
                },
            })
        }

        fn names(
            &self,
            _ctx: &(),
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if name == "keep" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }

        fn shape(
            &self,
            _ctx: &(),
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(&(), input)
        }
    }

    let s = Scratch::new("collapse-pruned-obs");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("bar"), b"new-leaf");
    write_file(target.join("bar/drop"), b"drop");
    write_file(target.join("bar/keep"), b"keep");

    let report = SyncStream::bind(
        PruneKeepObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(matches!(
        report.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    assert!(target.join("bar").is_dir());
    assert_eq!(fs::read(target.join("bar/drop")).unwrap(), b"drop");
    assert_eq!(fs::read(target.join("bar/keep")).unwrap(), b"keep");
}

/// 11. CRITICAL regression: pre-existing collider at `dst` during `O_CREAT | O_EXCL`
///     direct file creation MUST fail with `AlreadyExists` and leave the collider untouched!
#[test]
fn direct_create_preserves_preexisting_collider_on_already_exists() {
    struct RacingColliderEffect {
        target_root: PathBuf,
        inner: MirrorEffectPolicy,
    }

    impl EffectPolicy<()> for RacingColliderEffect {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            self.inner.select(builder)?;
            // Simulate a concurrent external creation racing between observation and `create_new(true)`.
            write_file(
                self.target_root.join("collide.txt"),
                b"pre-existing-collider-must-survive",
            );
            Ok(())
        }
    }

    let s = Scratch::new("collider-preserve");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();
    write_file(donor.join("collide.txt"), b"incoming-donor-bytes");

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        RacingColliderEffect {
            target_root: target.clone(),
            inner: MirrorEffectPolicy::default(),
        },
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    match &report.lanes[0].outcome {
        LaneOutcome::Failed { primary, .. } => {
            assert_eq!(primary.stage, "create_file_excl");
            assert_eq!(primary.relative, Path::new("collide.txt"));
        }
        other => panic!("expected Failed on AlreadyExists collider, got {other:?}"),
    }

    assert!(
        target.join("collide.txt").is_file(),
        "pre-existing collider MUST NOT be deleted"
    );
    assert_eq!(
        fs::read(target.join("collide.txt")).unwrap(),
        b"pre-existing-collider-must-survive",
        "pre-existing collider contents MUST survive untouched"
    );
}

/// 12. HIGH regression: `StreamScope::is_pinned()` pins paired `Visible` directories that
///     either had read-only permissions temporarily relaxed OR carry a pending `desired_mode`,
///     so `pause()` returns `BusyPinnedRegion` and `drain_and_pause()` restores/finalizes
///     permissions before emitting `PartsV6`.
#[cfg(all(unix, feature = "experimental-continuation"))]
#[test]
fn quiescent_pause_pins_relaxed_and_desired_mode_paired_dirs_and_restores_on_drain() {
    // Subcase A: read-only (`0555`) paired directory temporarily relaxed during `Step::Group`.
    let s = Scratch::new("quiescent-relaxed-dir");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("a_ro/created.txt"), b"new-in-ro");
    write_file(donor.join("a_ro/sub/inner.txt"), b"inner");
    write_file(donor.join("b_paired/two.txt"), b"two");
    fs::create_dir_all(target.join("a_ro/sub")).unwrap();
    fs::create_dir_all(target.join("b_paired")).unwrap();
    set_mode(target.join("a_ro"), 0o555);

    let mut qsync = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Step 1: root commits paired children `[a_ro, b_paired]` (not yet relaxed -> quiescent).
    assert!(qsync.step_once().unwrap());
    assert!(!qsync.is_pinned());

    // Step 2: visiting `a_ro` creates `created.txt` (relaxing `a_ro` from 0555 -> 0755)
    // and commits paired child `a_ro/sub`. Now `a_ro` is open with `relaxed_permissions.is_some()`!
    assert!(qsync.step_once().unwrap());
    assert!(qsync.is_pinned(), "relaxed paired directory MUST be pinned");
    assert_eq!(qsync.pause().unwrap(), PauseStatus::BusyPinnedRegion);
    assert_eq!(
        get_mode(target.join("a_ro")),
        0o755,
        "still temporarily relaxed while pinned"
    );

    // `drain_and_pause()` finishes `a_ro/sub` and `a_ro`, restoring `a_ro` to `0555` before pausing!
    let drained = qsync.drain_and_pause().unwrap();
    let mode_after_drain = get_mode(target.join("a_ro"));
    assert_eq!(drained.version, PARTS_V7_VERSION);
    assert_eq!(
        mode_after_drain, 0o555,
        "drain_and_pause MUST restore 0555 before emitting PartsV6"
    );
    assert!(
        !target.join("b_paired/two.txt").exists(),
        "must stop before b_paired"
    );

    // Resume from `PartsV6` completes `b_paired`, while `a_ro` remains `0555`.
    let resumed = QuiescentSync::resume(
        drained,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let final_ro_mode = get_mode(target.join("a_ro"));
    set_mode(target.join("a_ro"), 0o755);

    assert_eq!(resumed.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(final_ro_mode, 0o555);
    assert_eq!(
        fs::read(target.join("a_ro/created.txt")).unwrap(),
        b"new-in-ro"
    );
    assert_eq!(
        fs::read(target.join("a_ro/sub/inner.txt")).unwrap(),
        b"inner"
    );
    assert_eq!(fs::read(target.join("b_paired/two.txt")).unwrap(), b"two");

    // Subcase B: paired directory opened with `ScopeKind::Visible { desired_mode: Some(0o750) }`.
    struct DesiredModeKeepDirEffect;
    impl EffectPolicy<()> for DesiredModeKeepDirEffect {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let summary = builder.entry_summary(idx);
                if summary.omitted {
                    continue;
                }
                if builder.entry(idx).rel == Path::new("a_mode")
                    && matches!(
                        summary.source_kind,
                        SourceObservation::Observed(Available::Present(Kind::Directory))
                    )
                    && summary.target_kind == Available::Present(Kind::Directory)
                {
                    builder.keep_dir(idx, (), Some(0o750))?;
                } else {
                    match (summary.source_kind, summary.target_kind) {
                        (
                            SourceObservation::Observed(Available::Present(Kind::Directory)),
                            Available::Present(Kind::Directory),
                        ) => {
                            builder.keep_dir(idx, (), None)?;
                        }
                        (
                            SourceObservation::Observed(Available::Present(Kind::File)),
                            Available::Absent,
                        ) => {
                            builder.create_leaf(idx)?;
                        }
                        _ => builder.keep(idx)?,
                    }
                }
            }
            Ok(())
        }
    }

    let s2 = Scratch::new("quiescent-desired-mode-dir");
    let donor2 = s2.path("donor");
    let target2 = s2.path("target");
    write_file(donor2.join("a_mode/one.txt"), b"one");
    write_file(donor2.join("b_paired/two.txt"), b"two");
    fs::create_dir_all(target2.join("a_mode")).unwrap();
    set_mode(target2.join("a_mode"), 0o755);
    fs::create_dir_all(target2.join("b_paired")).unwrap();

    let mut qsync2 = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        DesiredModeKeepDirEffect,
        &donor2,
        vec![StreamLaneSpec::writer(&target2, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Step 1: root commits inert `PendingWriter(Visible { desired_mode: Some(0o750) })` for `a_mode` (not yet entered).
    assert!(qsync2.step_once().unwrap());
    assert!(
        !qsync2.is_pinned(),
        "unentered pending child is inert before entry"
    );
    assert_eq!(get_mode(target2.join("a_mode")), 0o755);

    // Step 2: entering `a_mode` materializes `Visible { desired_mode: Some(0o750) }` -> NOW pinned!
    assert!(qsync2.step_once().unwrap());
    assert!(
        qsync2.is_pinned(),
        "entered paired directory with desired_mode MUST be pinned"
    );
    assert_eq!(qsync2.pause().unwrap(), PauseStatus::BusyPinnedRegion);
    assert_eq!(get_mode(target2.join("a_mode")), 0o755);

    let drained2 = qsync2.drain_and_pause().unwrap();
    assert_eq!(
        get_mode(target2.join("a_mode")),
        0o750,
        "drain_and_pause MUST finalize desired_mode"
    );
    assert!(
        !target2.join("b_paired/two.txt").exists(),
        "must stop before b_paired"
    );

    let resumed2 = QuiescentSync::resume(
        drained2,
        ObserveAll::including_one_sided(),
        DesiredModeKeepDirEffect,
        WalkerConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(resumed2.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(get_mode(target2.join("a_mode")), 0o750);
    assert_eq!(fs::read(target2.join("b_paired/two.txt")).unwrap(), b"two");
}

/// 13. MEDIUM-HIGH regression: secondary cleanup errors survive BOTH intra-group failure
///     (uncommitted sibling scopes) AND root `Step::Finish` finalization failure!
#[test]
fn secondary_cleanup_errors_preserved_on_intra_group_and_root_finish_failures() {
    // Case A: failure inside an entered child scope `a_dir` where cleaning up `a_dir`
    // returns a secondary cleanup error (must survive in `LaneOutcome::Failed`!).
    let s1 = Scratch::new("sec-err-entered-child");
    let donor1 = s1.path("donor");
    let target1 = s1.path("target");
    write_file(donor1.join("a_dir/b_boom.txt"), b"boom");
    fs::create_dir(&target1).unwrap();

    let faults1 = StreamFaults::new();
    faults1.inject_write_error("a_dir/b_boom.txt", "primary child write error");
    faults1.inject_cleanup_error("a_dir", "secondary child cleanup error");

    let report1 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor1,
        vec![StreamLaneSpec::writer(
            &target1,
            ScopeOptions {
                faults: faults1,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    match &report1.lanes[0].outcome {
        LaneOutcome::Failed {
            primary,
            secondary_cleanup,
            ..
        } => {
            assert!(
                primary.message.contains("primary child write error"),
                "primary: {primary}"
            );
            assert!(
                secondary_cleanup
                    .iter()
                    .any(|e| e.relative == Path::new("a_dir")
                        && e.message.contains("secondary child cleanup error")),
                "child secondary cleanup error must survive in LaneOutcome::Failed, got {secondary_cleanup:?}"
            );
        }
        other => panic!("expected Failed on child error, got {other:?}"),
    }

    // Case B: root `Step::Finish` finalization failure where root `cleanup_on_failure`
    // ALSO fails (no subsequent `Step::Cleanup` runs for root!).
    let s2 = Scratch::new("sec-err-root-finish");
    let donor2 = s2.path("donor");
    let target2 = s2.path("target");
    write_file(donor2.join("ok.txt"), b"ok");
    fs::create_dir(&target2).unwrap();

    let faults2 = StreamFaults::new();
    faults2.inject_finalize_error("", "primary root finalize error");
    faults2.inject_cleanup_error("", "secondary root cleanup error");

    let report2 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor2,
        vec![StreamLaneSpec::writer(
            &target2,
            ScopeOptions {
                faults: faults2,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    match &report2.lanes[0].outcome {
        LaneOutcome::Failed {
            primary,
            secondary_cleanup,
            ..
        } => {
            assert!(
                primary.message.contains("primary root finalize error"),
                "primary: {primary}"
            );
            assert!(
                secondary_cleanup.iter().any(|e| e.relative == Path::new("")
                    && e.message.contains("secondary root cleanup error")),
                "root Finish secondary cleanup error must survive in LaneOutcome::Failed, got {secondary_cleanup:?}"
            );
        }
        other => panic!("expected Failed on root finalize error, got {other:?}"),
    }
}

/// 14. MEDIUM-HIGH regression: `MirrorEffectPolicy::prepare` fails closed on
///     `Comparison::Unsupported` (instead of silently lowering to `ReplaceLeaf`
///     and overwriting the target file!).
#[cfg(not(feature = "file-comparison"))]
#[test]
fn mirror_effect_policy_fails_closed_on_unsupported_comparison_without_overwriting_target() {
    struct ExactBytesObsPolicy;
    impl ObservationPolicy for ExactBytesObsPolicy {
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
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            Ok(ShapeDecision::compare(
                ComparisonRecipe::exact_bytes(),
                SideDemands {
                    source: Demand {
                        attributes: true,
                        literal_link: false,
                        xattrs: None,
                    },
                    target: Demand {
                        attributes: true,
                        literal_link: false,
                        xattrs: None,
                    },
                },
            ))
        }
    }

    let s = Scratch::new("mirror-fail-closed-unsupported");
    let donor = s.path("donor");
    let target = s.path("target");
    // Identical length so cheap stat precheck passes and invokes the heavy `exact_bytes` stage
    // (which yields `Comparison::Unsupported` without `file-comparison`!).
    write_file(donor.join("item.bin"), b"donor-payload-16");
    write_file(target.join("item.bin"), b"target-untouched");

    let report = SyncStream::bind(
        ExactBytesObsPolicy,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    match &report.lanes[0].outcome {
        LaneOutcome::Failed { primary, .. } => {
            assert_eq!(primary.stage, "prepare");
            assert_eq!(primary.relative, Path::new("item.bin"));
            assert!(
                primary.message.contains("unsupported comparison"),
                "expected fail-closed unsupported comparison error, got: {}",
                primary.message
            );
        }
        other => panic!("expected Failed on Unsupported comparison, got {other:?}"),
    }

    assert_eq!(
        fs::read(target.join("item.bin")).unwrap(),
        b"target-untouched",
        "target file MUST survive untouched when comparison is Unsupported"
    );
}

// ============================================================================
// Bucket A1: Explicit Write-Operation Root Binding, Collapse Lane-ID/Policy,
// Negative Boundary Witnesses, and Lane-Permutation Invariant
// ============================================================================

/// A1 Witness 1: Missing donor root with a real receiver containing `local` MUST fail
/// `SyncStream::bind` cleanly (never silently treat missing donor as `Absent` and delete `local`!).
#[test]
fn negative_witness_missing_donor_root_refuses_bind_and_preserves_receiver() {
    let s = Scratch::new("a1-missing-donor");
    let missing_donor = s.path("absent-donor");
    let target = s.path("target");
    fs::create_dir(&target).unwrap();
    write_file(target.join("local"), b"mine");

    let res = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &missing_donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    );
    assert!(
        res.is_err(),
        "binding a writer with a missing donor root MUST fail"
    );
    assert_eq!(
        fs::read(target.join("local")).unwrap(),
        b"mine",
        "receiver file MUST remain untouched when donor root is missing"
    );
}

/// A1 Witness 2: Symlink target root pointing to another real directory MUST fail
/// `SyncStream::bind` cleanly (never write through the symlink into its referent!).
#[cfg(unix)]
#[test]
fn negative_witness_symlink_target_root_refuses_bind_and_preserves_referent() {
    use std::os::unix::fs::symlink;

    let s = Scratch::new("a1-symlink-target");
    let donor = s.path("donor");
    let holder = s.path("holder");
    let referent = s.path("referent");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&holder).unwrap();
    fs::create_dir(&referent).unwrap();
    write_file(donor.join("new"), b"new");
    let alias = holder.join("alias");
    symlink(&referent, &alias).unwrap();

    let res = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&alias, ScopeOptions::default())],
        SyncStreamConfig::default(),
    );
    assert!(
        res.is_err(),
        "binding a writer with a symlink target root MUST fail"
    );
    assert!(
        !referent.join("new").exists(),
        "referent directory MUST remain untouched when target root is a symlink"
    );

    // Also verify symlink donor root is rejected for writers.
    let donor_alias = holder.join("donor_alias");
    symlink(&donor, &donor_alias).unwrap();
    let target_ok = s.path("target_ok");
    fs::create_dir(&target_ok).unwrap();
    let res_donor = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor_alias,
        vec![StreamLaneSpec::writer(&target_ok, ScopeOptions::default())],
        SyncStreamConfig::default(),
    );
    assert!(
        res_donor.is_err(),
        "binding a writer with a symlink donor root MUST fail"
    );
}

/// A1 Root-Binding Matrix: overlapping writer roots / source-target overlaps / reader-writer
/// target overlaps fail bind; independent read-only aliases succeed; explicit `CreateOnly` and
/// `Clear` stay distinct from `Mirror`.
#[test]
fn write_root_binding_rejects_overlaps_and_distinguishes_create_only_and_clear_while_allowing_readonly_aliases()
 {
    let s = Scratch::new("a1-root-matrix");
    let donor = s.path("donor");
    let target_a = s.path("target_a");
    let target_b = s.path("target_b");
    write_file(donor.join("f.txt"), b"donor");
    fs::create_dir(&target_a).unwrap();
    fs::create_dir(&target_b).unwrap();

    // 1. Source == writer target -> rejected.
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&donor, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .is_err()
    );

    // 2. Writer target inside source -> rejected.
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(
                donor.join("sub"),
                ScopeOptions::default()
            )],
            SyncStreamConfig::default(),
        )
        .is_err()
    );

    // 3. Overlapping writer targets (identical and nested) -> rejected.
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
                StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
            ],
            SyncStreamConfig::default(),
        )
        .is_err()
    );
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
                StreamLaneSpec::writer(target_a.join("nested"), ScopeOptions::default()),
            ],
            SyncStreamConfig::default(),
        )
        .is_err()
    );

    // 4. Read-only lane overlapping a writer target -> rejected.
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
                StreamLaneSpec::read_only(&target_a),
            ],
            SyncStreamConfig::default(),
        )
        .is_err()
    );

    // 5. Independent read-only aliases (two readers on same target, or reader on donor alongside disjoint writer) -> ALLOWED!
    let ro_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::read_only(&target_b),
            StreamLaneSpec::read_only(&target_b),
            StreamLaneSpec::read_only(&donor),
            StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
        ],
        SyncStreamConfig::default(),
    )
    .expect("independent read-only aliases must be allowed")
    .run_to_completion()
    .unwrap();
    assert!(
        ro_report
            .lanes
            .iter()
            .all(|l| l.outcome == LaneOutcome::Completed)
    );
    assert_eq!(fs::read(target_a.join("f.txt")).unwrap(), b"donor");

    // 6. Explicit `CreateOnly`: rejects existing target root, succeeds on absent target root!
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::create_only(
                &target_b,
                ScopeOptions::default()
            )],
            SyncStreamConfig::default(),
        )
        .is_err(),
        "CreateOnly must reject an existing target root"
    );
    let fresh = s.path("fresh_create_only");
    let created = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::create_only(&fresh, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .expect("CreateOnly must accept an absent target root")
    .run_to_completion()
    .unwrap();
    assert_eq!(created.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(fresh.join("f.txt")).unwrap(), b"donor");

    // 7. Explicit `Clear`: clears existing target root cleanly even when donor path is absent!
    let clear_target = s.path("clear_target");
    write_file(clear_target.join("old.txt"), b"remove-me");
    write_file(clear_target.join("sub/nested.txt"), b"remove-nested");
    let cleared = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        s.path("nonexistent-donor-for-clear"),
        vec![StreamLaneSpec::clear(
            &clear_target,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .expect("Clear must bind cleanly without a donor root")
    .run_to_completion()
    .unwrap();
    assert_eq!(cleared.lanes[0].outcome, LaneOutcome::Completed);
    assert!(
        fs::read_dir(&clear_target).unwrap().next().is_none(),
        "Clear must remove all target entries"
    );
}

/// A1 Witness 3: Donor file `d` vs receiver `d/local` with `remove_target_only = false` MUST
/// refuse `Collapse` BEFORE deleting `d/local` or any sibling like `d/a-removable`!
#[test]
fn negative_witness_collapse_honors_remove_target_only_false_before_any_deletion() {
    let s = Scratch::new("a1-collapse-update");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("d"), b"new");
    write_file(target.join("d/a-removable"), b"first");
    write_file(target.join("d/local"), b"mine");

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_remove_target_only(false),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(
        matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
        "remove_target_only=false MUST refuse nonempty Collapse, got {:?}",
        report.lanes[0].outcome
    );
    assert!(target.join("d").is_dir());
    assert_eq!(fs::read(target.join("d/a-removable")).unwrap(), b"first");
    assert_eq!(fs::read(target.join("d/local")).unwrap(), b"mine");
    assert_eq!(report.lanes[0].accounting.progress.files_removed, 0);
}

/// A1 Witness 4: Multi-lane `Collapse` on lane 1 where `shape` refuses `local` ONLY on lane 1
/// MUST pass original `lane == 1` and shifted `parent_rel == "d"` into preflight, preserving
/// `b/d/local` and `b/d/a-removable` while lane 0 completes!
#[test]
fn negative_witness_multilane_collapse_preflight_preserves_original_lane_id_and_logical_path() {
    struct Lane1RefuseLocal {
        seen_lane_for_local: Arc<AtomicUsize>,
    }

    impl ObservationPolicy for Lane1RefuseLocal {
        type Context = ();

        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }

        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            if input.name == "local" {
                self.seen_lane_for_local
                    .store(input.lane, Ordering::Relaxed);
                assert_eq!(
                    input.parent_rel,
                    Path::new("d"),
                    "preflight must shift parent_rel"
                );
                if input.lane == 1 {
                    return Err(PolicyError::new("lane 1 refused d/local"));
                }
            }
            ObserveAll::including_one_sided().shape(ctx, input)
        }
    }

    let s = Scratch::new("a1-collapse-lane1");
    let donor = s.path("donor");
    let target_a = s.path("target_a");
    let target_b = s.path("target_b");
    write_file(donor.join("d"), b"new");
    fs::create_dir(&target_a).unwrap();
    write_file(target_b.join("d/a-removable"), b"must-not-be-deleted");
    write_file(target_b.join("d/local"), b"mine");

    let seen_lane = Arc::new(AtomicUsize::new(usize::MAX));
    let report = SyncStream::bind(
        Lane1RefuseLocal {
            seen_lane_for_local: Arc::clone(&seen_lane),
        },
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
            StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
        ],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(
        seen_lane.load(Ordering::Relaxed),
        1,
        "preflight MUST report original receiver lane 1"
    );
    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target_a.join("d")).unwrap(), b"new");
    assert!(
        matches!(report.lanes[1].outcome, LaneOutcome::Failed { .. }),
        "lane 1 MUST fail collapse preflight, got {:?}",
        report.lanes[1].outcome
    );
    assert!(target_b.join("d").is_dir());
    assert_eq!(
        fs::read(target_b.join("d/a-removable")).unwrap(),
        b"must-not-be-deleted"
    );
    assert_eq!(fs::read(target_b.join("d/local")).unwrap(), b"mine");
}

/// A1 Invariant: Cohort projection / lane-permutation invariance.
/// Running receiver B alone, in `[A, B]`, and in `[B, A]` (remapping policy rules by receiver
/// identity) MUST give B identical admitted names, decisions, logical error, coverage,
/// progress, finishes, and installed filesystem tree!
#[test]
fn lane_permutation_invariant_for_cohort_projection() {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct TreeSnapshot {
        dirs: Vec<PathBuf>,
        files: BTreeMap<PathBuf, Vec<u8>>,
    }

    fn snapshot_tree(root: &Path) -> TreeSnapshot {
        let mut dirs = Vec::new();
        let mut files = BTreeMap::new();
        fn walk(
            root: &Path,
            cur: &Path,
            dirs: &mut Vec<PathBuf>,
            files: &mut BTreeMap<PathBuf, Vec<u8>>,
        ) {
            let mut entries: Vec<_> = fs::read_dir(cur).unwrap().map(|e| e.unwrap()).collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let p = e.path();
                let rel = p.strip_prefix(root).unwrap().to_path_buf();
                if e.file_type().unwrap().is_dir() {
                    dirs.push(rel);
                    walk(root, &p, dirs, files);
                } else {
                    files.insert(rel, fs::read(&p).unwrap());
                }
            }
        }
        walk(root, root, &mut dirs, &mut files);
        TreeSnapshot { dirs, files }
    }

    struct ReceiverKeyedObs {
        b_lane: usize,
        b_admitted_names: Arc<Mutex<Vec<PathBuf>>>,
    }

    impl ObservationPolicy for ReceiverKeyedObs {
        type Context = ();

        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }

        fn names(
            &self,
            _ctx: &(),
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if name == "skip" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }

        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            let rel = if input.parent_rel.as_os_str().is_empty() {
                PathBuf::from(input.name)
            } else {
                input.parent_rel.join(input.name)
            };
            if input.lane == self.b_lane {
                self.b_admitted_names.lock().unwrap().push(rel);
            }
            ObserveAll::including_one_sided().shape(ctx, input)
        }
    }

    struct ReceiverKeyedEffect {
        b_lane: usize,
        inner: MirrorEffectPolicy,
    }

    impl EffectPolicy<()> for ReceiverKeyedEffect {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            self.inner.select(builder)
        }

        fn check_collapse_descendant(
            &self,
            lane: usize,
            ctx: &(),
            logical_rel: &Path,
            entry: EntryView<'_>,
        ) -> Result<(), EffectError> {
            if lane == self.b_lane && entry.name == "protected" {
                return Err(EffectError::refused(
                    "b_protected",
                    logical_rel,
                    "receiver B protects z/protected",
                ));
            }
            self.inner
                .check_collapse_descendant(lane, ctx, logical_rel, entry)
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    struct BProjection {
        admitted_names: Vec<PathBuf>,
        outcome: LaneOutcome,
        progress: diff_dirs_transfer_sync::Progress,
        visible_completed: usize,
        finishes: Vec<PathBuf>,
        last_coverage: Option<diff_dirs_tree_compare::Coverage>,
        tree: TreeSnapshot,
    }

    let run_case = |tag: &str, mode: &str| -> BProjection {
        let s = Scratch::new(tag);
        let donor = s.path("donor");
        let target_a = s.path("target_a");
        let target_b = s.path("target_b");

        // Shared donor:
        // - `a_shared/file.txt` (updated on B, absent on A)
        // - `c_collapse` file (collapses `c_collapse/` on A cleanly, vetoed on B by `z/protected`!)
        // - `skip` (pruned)
        write_file(donor.join("a_shared/file.txt"), b"donor-v2");
        write_file(donor.join("c_collapse"), b"replacement-leaf");
        write_file(donor.join("skip"), b"pruned");

        // Receiver A: empty `a_shared` absent, removable `c_collapse/a-removable` & `c_collapse/z/protected` (NOT protected for A!).
        fs::create_dir(&target_a).unwrap();
        write_file(target_a.join("c_collapse/a-removable"), b"a-rem");
        write_file(target_a.join("c_collapse/z/protected"), b"a-can-remove");

        // Receiver B: paired `a_shared/file.txt` (old), `a_shared/extra.txt` (target-only removed),
        // and `c_collapse/{a-removable, z/protected}` (protected ONLY for B!).
        write_file(target_b.join("a_shared/file.txt"), b"old-b");
        write_file(target_b.join("a_shared/extra.txt"), b"remove-me");
        write_file(target_b.join("c_collapse/a-removable"), b"b-must-survive");
        write_file(target_b.join("c_collapse/z/protected"), b"b-protected");

        let (lanes, b_lane) = match mode {
            "B_alone" => (
                vec![StreamLaneSpec::writer(&target_b, ScopeOptions::default())],
                0,
            ),
            "A_B" => (
                vec![
                    StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
                    StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
                ],
                1,
            ),
            "B_A" => (
                vec![
                    StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
                    StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
                ],
                0,
            ),
            _ => unreachable!(),
        };

        let admitted = Arc::new(Mutex::new(Vec::new()));
        let report = SyncStream::bind(
            ReceiverKeyedObs {
                b_lane,
                b_admitted_names: Arc::clone(&admitted),
            },
            ReceiverKeyedEffect {
                b_lane,
                inner: MirrorEffectPolicy::default(),
            },
            &donor,
            lanes,
            SyncStreamConfig {
                retain_finished_paths: true,
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        // When A is present, verify A succeeded independently (collapsed its `c_collapse` cleanly!).
        if mode != "B_alone" {
            let a_lane = 1 - b_lane;
            assert_eq!(report.lanes[a_lane].outcome, LaneOutcome::Completed);
            assert_eq!(
                fs::read(target_a.join("c_collapse")).unwrap(),
                b"replacement-leaf"
            );
        }

        let b_rep = &report.lanes[b_lane];
        assert!(matches!(b_rep.outcome, LaneOutcome::Failed { .. }));
        assert_eq!(
            fs::read(target_b.join("c_collapse/a-removable")).unwrap(),
            b"b-must-survive"
        );
        assert_eq!(
            fs::read(target_b.join("c_collapse/z/protected")).unwrap(),
            b"b-protected"
        );

        let mut names = admitted.lock().unwrap().clone();
        names.sort();
        BProjection {
            admitted_names: names,
            outcome: b_rep.outcome.clone(),
            progress: b_rep.accounting.progress.clone(),
            visible_completed: b_rep.accounting.visible_completed,
            finishes: b_rep.finishes.clone(),
            last_coverage: b_rep.last_coverage,
            tree: snapshot_tree(&target_b),
        }
    };

    let b_alone = run_case("a1-perm-b", "B_alone");
    let b_in_ab = run_case("a1-perm-ab", "A_B");
    let b_in_ba = run_case("a1-perm-ba", "B_A");

    assert_eq!(b_alone, b_in_ab, "B alone vs B in [A, B] MUST be identical");
    assert_eq!(b_alone, b_in_ba, "B alone vs B in [B, A] MUST be identical");
}

// ============================================================================
// Bucket A2: Lazy Child Scope Opening, Safe Lifecycle Controls & Drop Backstop,
// and Unified `SoftFailFast` on Observation/Route Failures
// ============================================================================

/// A2 Witness 1: After 1 `step_once()` over 64 absent `PrivateStaged` sibling directories,
/// 0 physical stages exist on disk, `is_pinned() == false`, and `drain_and_pause()` publishes
/// 0 unentered siblings! Resuming `PartsV6` then materializes and publishes all 64 cleanly.
#[cfg(feature = "experimental-continuation")]
#[test]
fn lazy_child_opening_creates_zero_stages_over_64_absent_private_siblings_and_drain_publishes_zero()
{
    let s = Scratch::new("a2-lazy-64-siblings");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();
    #[cfg(unix)]
    set_mode(&target, 0o755);
    for i in 0..64 {
        fs::create_dir(donor.join(format!("d{i:02}"))).unwrap();
    }

    let mut q = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_create_mode(CreateMode::PrivateStaged),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();

    assert!(q.step_once().unwrap());
    assert!(
        !q.is_pinned(),
        "64 unentered inert pending siblings must NOT pin"
    );
    assert_eq!(
        fs::read_dir(&target).unwrap().count(),
        0,
        "lazy child opening MUST create 0 physical stages on disk after root step"
    );
    assert_eq!(q.stream().metrics().active_live_batches, 0);
    assert_eq!(q.stream().metrics().active_route_nodes, 2);

    let parts = q.drain_and_pause().unwrap();
    assert_eq!(
        fs::read_dir(&target).unwrap().count(),
        0,
        "drain_and_pause MUST publish 0 unentered siblings"
    );
    assert_eq!(parts.lanes[0].visible_completed, 0);
    assert!(parts.lanes[0].finishes.is_empty());

    // Round-trip through JSON and resume: all 64 directories are created and published via PrivateStaged!
    let json = serde_json::to_string(&parts).unwrap();
    let decoded: PartsV7<()> = serde_json::from_str(&json).unwrap();
    let report = QuiescentSync::resume(
        decoded,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_create_mode(CreateMode::PrivateStaged),
        WalkerConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read_dir(&target).unwrap().count(), 64);
    assert_no_stage_artifacts(&target);
}

/// A2 Witness 2: `SyncStream::abort_and_drain()` admits no fresh work, unwinds started scopes
/// cleanly (deleting unpublished stages), and returns any secondary cleanup errors.
#[test]
fn abort_and_drain_admits_no_fresh_work_unwinds_started_scopes_and_returns_cleanup_errors() {
    let s = Scratch::new("a2-abort-and-drain");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("a_started/nested/file.txt"), b"nested");
    write_file(donor.join("b_never_entered/file.txt"), b"never");
    fs::create_dir(&target).unwrap();
    #[cfg(unix)]
    set_mode(&target, 0o755);

    let faults = StreamFaults::new();
    faults.inject_cleanup_error("a_started", "injected abort cleanup error");

    let mut stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_create_mode(CreateMode::PrivateStaged),
        &donor,
        vec![StreamLaneSpec::writer(
            &target,
            ScopeOptions {
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Step 1: root commits inert pending `[a_started, b_never_entered]`.
    assert!(stream.step_once().unwrap());
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    // Step 2: enters `a_started`, materializing its PrivateStage on disk!
    assert!(stream.step_once().unwrap());
    assert_eq!(
        fs::read_dir(&target).unwrap().count(),
        1,
        "a_started PrivateStage should exist"
    );

    // Abort & drain: must unwind `a_started` (deleting its stage + returning cleanup error)
    // and NEVER enter or create `b_never_entered`!
    let cleanup_errors = stream.abort_and_drain("caller cancelled").unwrap();
    assert_eq!(cleanup_errors.len(), 1);
    assert!(
        cleanup_errors[0]
            .message
            .contains("injected abort cleanup error")
    );
    assert!(!target.join("a_started").exists());
    assert!(!target.join("b_never_entered").exists());
    assert_no_stage_artifacts(&target);

    let report = stream.into_report();
    match &report.lanes[0].outcome {
        LaneOutcome::Failed {
            primary,
            secondary_cleanup,
            visible_completed,
        } => {
            assert!(primary.message.contains("caller cancelled"));
            assert_eq!(secondary_cleanup.len(), 1);
            assert_eq!(*visible_completed, 0);
        }
        other => panic!("expected Failed after abort_and_drain, got {other:?}"),
    }
}

/// A2 Witness 3: Best-effort `Drop` backstop restores relaxed `0550` permissions AND cleans
/// unpublished stages (in child-before-parent order) when a stepped writer is abandoned early.
#[cfg(unix)]
#[test]
fn drop_backstop_restores_relaxed_0550_dir_and_cleans_unpublished_stage_on_early_abandonment() {
    // Subcase A: root `0550` relaxed during step 1, then abandoned by `drop(stream)`.
    let s1 = Scratch::new("a2-drop-0550");
    let donor1 = s1.path("donor");
    let target1 = s1.path("target");
    write_file(donor1.join("x"), b"new");
    fs::create_dir(&target1).unwrap();
    set_mode(&target1, 0o550);

    {
        let mut st = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor1,
            vec![StreamLaneSpec::writer(&target1, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap();
        assert!(st.step_once().unwrap());
        assert_eq!(get_mode(&target1), 0o750, "relaxed while active");
        // Drop without finishing!
    }
    let mode_after_drop = get_mode(&target1);
    set_mode(&target1, 0o755);
    assert_eq!(
        mode_after_drop, 0o550,
        "Drop backstop MUST restore relaxed 0550 directory"
    );

    // Subcase B: `0550` parent relaxed to create child `PrivateStage`, then dropped ->
    // child stage MUST be removed BEFORE parent restores `0550`!
    let s2 = Scratch::new("a2-drop-nested-stage");
    let donor2 = s2.path("donor");
    let target2 = s2.path("target");
    write_file(donor2.join("sub/nested/f"), b"data");
    fs::create_dir(&target2).unwrap();
    set_mode(&target2, 0o550);

    {
        let mut st = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_create_mode(CreateMode::PrivateStaged),
            &donor2,
            vec![StreamLaneSpec::writer(&target2, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap();
        assert!(st.step_once().unwrap()); // root
        assert!(st.step_once().unwrap()); // enters `sub`, relaxing `target2` and creating stage
        assert_eq!(get_mode(&target2), 0o750);
        // Abandon early!
    }
    let mode2 = get_mode(&target2);
    set_mode(&target2, 0o755);
    assert_eq!(
        mode2, 0o550,
        "parent 0550 MUST be restored after child stage drops"
    );
    assert_no_stage_artifacts(&target2);
}

/// A2 Witness 4: Unified `SoftFailFast` stops peer lane B when lane A fails in
/// `ObservationPolicy::shape()` (observation failure, NOT only effect failure)!
#[test]
fn unified_soft_fail_fast_stops_peer_on_observation_shape_failure() {
    struct DenyInShape;
    impl ObservationPolicy for DenyInShape {
        type Context = ();
        fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(r)
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            if input.name == "deny" {
                return Err(PolicyError::new("refused in shape"));
            }
            ObserveAll::including_one_sided().shape(ctx, input)
        }
    }

    let s = Scratch::new("a2-soft-fail-fast-obs");
    let donor = s.path("donor");
    let target_a = s.path("target_a");
    let target_b = s.path("target_b");
    write_file(donor.join("later/x"), b"new");
    write_file(target_a.join("deny"), b"deny");
    fs::create_dir(&target_b).unwrap();

    let report = SyncStream::bind(
        DenyInShape,
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
            StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
        ],
        SyncStreamConfig {
            fail_policy: FailPolicy::SoftFailFast,
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(matches!(
        report.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    assert!(
        matches!(report.lanes[1].outcome, LaneOutcome::Failed { .. }),
        "SoftFailFast MUST abort peer lane B on observation failure, got {:?}",
        report.lanes[1].outcome
    );
    assert!(
        !target_b.join("later/x").exists(),
        "SoftFailFast MUST stop peer lane B from copying later/x after lane A failed in shape"
    );
}

// ============================================================================
// Bucket A3: Slot-Bound Lowering, Zero-Alloc Keep, Subtree Coverage Folding,
// Nearest-Unpublished-Owner Credit Rule, Typed EffectError & Symmetric NotRequested
// ============================================================================

/// A3 Witness 1: Slot-bound lowering validates and seals the entire immediate lane batch
/// BEFORE its first filesystem write — an invalid late choice stops the batch with ZERO
/// earlier writes and a typed `EffectErrorKind::InvalidChoice`!
#[test]
fn slot_bound_selection_stops_batch_before_first_write_on_invalid_late_choice() {
    struct InvalidLateChoice;
    impl EffectPolicy<()> for InvalidLateChoice {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            assert_eq!(builder.len(), 2);
            // Slot 0 (`a_first.txt`) is a valid absent donor file -> selected first.
            builder.create_leaf(0)?;
            // Slot 1 (`z_second.txt`) is ALSO a donor-only file, but we attempt an illegal
            // `remove_leaf` on it (absent target / present source)!
            builder.remove_leaf(1)?;
            Ok(())
        }
    }

    let s = Scratch::new("a3-invalid-late-choice");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("a_first.txt"), b"first");
    write_file(donor.join("z_second.txt"), b"second");
    fs::create_dir(&target).unwrap();

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        InvalidLateChoice,
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(matches!(
        report.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    assert_eq!(
        report.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| &e.kind),
        Some(&EffectErrorKind::InvalidChoice)
    );
    assert!(
        !target.join("a_first.txt").exists(),
        "invalid late choice MUST stop the batch BEFORE slot 0 is written to disk"
    );
    assert_eq!(report.lanes[0].accounting.visible_completed, 0);

    // Also verify missing slot selection fails at `seal()` before any earlier write!
    struct MissingSlotSelection;
    impl EffectPolicy<()> for MissingSlotSelection {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            // Select only slot 0, omitting slot 1!
            builder.create_leaf(0)?;
            Ok(())
        }
    }
    let report2 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MissingSlotSelection,
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(
        report2.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| &e.kind),
        Some(&EffectErrorKind::InvalidChoice)
    );
    assert!(!target.join("a_first.txt").exists());
}

/// A3 Witness 2: Subtree `Coverage` folding — pruning `p/skip` folds upward on `Step::Finish`
/// so root's `last_coverage` is `Coverage::Partial { pruned_children: 1 }`, never `Complete`!
#[test]
fn subtree_coverage_folds_nested_prunes_upward_to_root() {
    struct PruneSkip;
    impl ObservationPolicy for PruneSkip {
        type Context = ();
        fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(r)
        }
        fn names(
            &self,
            _: &(),
            _: &Path,
            name: &OsStr,
            _: SidePresence,
            _: EarlyHints,
        ) -> NameAdmission {
            if name == "skip" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }
        fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(c, i)
        }
    }

    let s = Scratch::new("a3-subtree-coverage");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir_all(donor.join("p")).unwrap();
    write_file(target.join("p/skip"), b"skip");

    let report = SyncStream::bind(
        PruneSkip,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        report.lanes[0].last_coverage,
        Some(Coverage::Partial { pruned_children: 1 }),
        "pruning p/skip MUST fold upward to mark root coverage Partial"
    );
    assert!(target.join("p/skip").exists());
}

/// A3 Witness 3: Nearest-unpublished-owner credit rule — nested `d/sub/file` reports
/// `visible_completed == 3` and `d/sub/deep/file` reports `4` in BOTH `VisibleDirect` and
/// `PrivateStaged`, while unpublished failure inside `PrivateStaged` still reports `0`!
#[test]
fn nearest_unpublished_owner_credit_rule_matches_across_visible_direct_and_private_staged() {
    // 2-level nesting: `d/sub/file` => 3 visible operations in BOTH modes.
    let s1 = Scratch::new("a3-credit-3");
    let donor1 = s1.path("donor");
    write_file(donor1.join("d/sub/file"), b"data");

    for mode in [CreateMode::VisibleDirect, CreateMode::PrivateStaged] {
        let tgt = s1.path(&format!("tgt_{mode:?}"));
        fs::create_dir(&tgt).unwrap();
        #[cfg(unix)]
        set_mode(&tgt, 0o755);
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_create_mode(mode),
            &donor1,
            vec![StreamLaneSpec::writer(&tgt, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            report.lanes[0].accounting.visible_completed, 3,
            "d/sub/file must report visible_completed==3 in {mode:?}"
        );
    }

    // 3-level nesting: `d/sub/deep/file` => 4 visible operations in BOTH modes,
    // and 0 visible operations on failure inside `d/sub/deep` under `PrivateStaged`!
    let s2 = Scratch::new("a3-credit-4");
    let donor2 = s2.path("donor");
    write_file(donor2.join("d/sub/deep/file"), b"deep-data");

    for mode in [CreateMode::VisibleDirect, CreateMode::PrivateStaged] {
        let tgt = s2.path(&format!("tgt_{mode:?}"));
        fs::create_dir(&tgt).unwrap();
        #[cfg(unix)]
        set_mode(&tgt, 0o755);
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_create_mode(mode),
            &donor2,
            vec![StreamLaneSpec::writer(&tgt, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            report.lanes[0].accounting.visible_completed, 4,
            "d/sub/deep/file must report visible_completed==4 in {mode:?}"
        );
    }

    let tgt_fail = s2.path("tgt_private_fail");
    fs::create_dir(&tgt_fail).unwrap();
    #[cfg(unix)]
    set_mode(&tgt_fail, 0o755);
    let faults = StreamFaults::new();
    faults.inject_write_error("d/sub/deep/file", "boom deep inside private stage");
    let fail_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_create_mode(CreateMode::PrivateStaged),
        &donor2,
        vec![StreamLaneSpec::writer(
            &tgt_fail,
            ScopeOptions {
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    match &fail_report.lanes[0].outcome {
        LaneOutcome::Failed {
            visible_completed, ..
        } => {
            assert_eq!(
                *visible_completed, 0,
                "unpublished PrivateStage failure MUST report 0 visible_completed"
            );
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(
        fail_report.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| &e.kind),
        Some(&EffectErrorKind::InjectedFault)
    );
    assert_no_stage_artifacts(&tgt_fail);
}

/// A3 Witness 4: Typed `EffectError` preserves structured `Collision` and `Refused` kinds
/// through `StreamLaneReport::primary_effect_error`.
#[test]
fn typed_effect_errors_preserve_collision_and_refused_kinds() {
    // 1. Refused (Collapse with remove_target_only = false)
    let s1 = Scratch::new("a3-typed-refused");
    let donor1 = s1.path("donor");
    let target1 = s1.path("target");
    write_file(donor1.join("d"), b"file");
    write_file(target1.join("d/local"), b"keep");
    let r1 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_remove_target_only(false),
        &donor1,
        vec![StreamLaneSpec::writer(&target1, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(
        r1.lanes[0].primary_effect_error.as_ref().map(|e| &e.kind),
        Some(&EffectErrorKind::Refused)
    );

    // 2. Collision (PrivateStaged publish hitting pre-existing destination)
    struct RaceCreateDir {
        target: PathBuf,
        inner: MirrorEffectPolicy,
    }
    impl EffectPolicy<()> for RaceCreateDir {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            self.inner.select(builder)?;
            if builder.relative() == Path::new("pkg") {
                fs::create_dir_all(self.target.join("pkg")).unwrap();
            }
            Ok(())
        }
    }
    let s2 = Scratch::new("a3-typed-collision");
    let donor2 = s2.path("donor");
    let target2 = s2.path("target");
    write_file(donor2.join("pkg/f.txt"), b"x");
    fs::create_dir(&target2).unwrap();
    #[cfg(unix)]
    set_mode(&target2, 0o755);
    let r2 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        RaceCreateDir {
            target: target2.clone(),
            inner: MirrorEffectPolicy::default().with_create_mode(CreateMode::PrivateStaged),
        },
        &donor2,
        vec![StreamLaneSpec::writer(&target2, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(
        r2.lanes[0].primary_effect_error.as_ref().map(|e| &e.kind),
        Some(&EffectErrorKind::Collision)
    );
    assert_no_stage_artifacts(&target2);
}

/// A3 Witness 5: Symmetric `DeclaredExact` `NotRequested` — early `SidePresence` distinguishes
/// `Requested` from `NotRequested` symmetrically on source and target, and unrequested target
/// entries surface as `Available::NotRequested` (0 target lstats, NEVER masquerading as `Absent`)!
#[test]
fn declared_exact_not_requested_is_symmetric_on_source_and_target() {
    use std::sync::Mutex;

    type SeenShapeRecord = (String, SourceObservation<Available<Kind>>, Available<Kind>);

    struct InspectDeclaredObs {
        seen_names: Arc<Mutex<Vec<(String, EarlySidePresence, EarlySidePresence)>>>,
        seen_shapes: Arc<Mutex<Vec<SeenShapeRecord>>>,
    }

    impl ObservationPolicy for InspectDeclaredObs {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }
        fn names(
            &self,
            _: &(),
            _: &Path,
            name: &OsStr,
            presence: SidePresence,
            _: EarlyHints,
        ) -> NameAdmission {
            self.seen_names.lock().unwrap().push((
                name.to_string_lossy().into_owned(),
                presence.source_state,
                presence.target_state,
            ));
            NameAdmission::Observe
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            self.seen_shapes.lock().unwrap().push((
                input.name.to_string_lossy().into_owned(),
                input.source_kind,
                input.target_kind,
            ));
            ObserveAll::including_one_sided().shape(ctx, input)
        }
    }

    let s = Scratch::new("a3-declared-symmetric");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("src_only_req.txt"), b"donor-new");
    // Target ALSO has `src_only_req.txt`, but target was NOT requested!
    // It MUST NOT masquerade as Absent and get overwritten!
    write_file(target.join("src_only_req.txt"), b"target-untouched");
    write_file(target.join("tgt_only_req.txt"), b"target-obsolete");

    let mut declared = std::collections::BTreeMap::new();
    declared.insert(
        PathBuf::new(),
        vec![
            DeclaredEntry {
                name: "src_only_req.txt".into(),
                source_requested: true,
                target_requested: false,
            },
            DeclaredEntry {
                name: "tgt_only_req.txt".into(),
                source_requested: false,
                target_requested: true,
            },
        ],
    );
    let input = DirectoryInput::DeclaredExact(declared);

    let seen_names = Arc::new(Mutex::new(Vec::new()));
    let seen_shapes = Arc::new(Mutex::new(Vec::new()));

    let report = SyncStream::bind(
        InspectDeclaredObs {
            seen_names: Arc::clone(&seen_names),
            seen_shapes: Arc::clone(&seen_shapes),
        },
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig {
            walker: WalkerConfig {
                input,
                ..WalkerConfig::default()
            },
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    // Exact 1 donor lstat (`src_only_req.txt`) and 1 target lstat (`tgt_only_req.txt`)!
    assert_eq!(report.metrics.observation.donor_listings, 0);
    assert_eq!(report.metrics.observation.target_listings, 0);
    assert_eq!(report.metrics.observation.donor_metadata_acquisitions, 1);
    assert_eq!(report.metrics.observation.target_metadata_acquisitions, 1);

    let names = seen_names.lock().unwrap();
    assert!(names.contains(&(
        "src_only_req.txt".to_owned(),
        EarlySidePresence::Requested,
        EarlySidePresence::NotRequested,
    )));
    assert!(names.contains(&(
        "tgt_only_req.txt".to_owned(),
        EarlySidePresence::NotRequested,
        EarlySidePresence::Requested,
    )));

    let shapes = seen_shapes.lock().unwrap();
    assert!(shapes.contains(&(
        "src_only_req.txt".to_owned(),
        SourceObservation::Observed(Available::Present(Kind::File)),
        Available::NotRequested,
    )));
    assert!(shapes.contains(&(
        "tgt_only_req.txt".to_owned(),
        SourceObservation::NotRequested,
        Available::Present(Kind::File),
    )));

    // Neither file was overwritten or deleted because `NotRequested` never masquerades as `Absent`!
    assert_eq!(
        fs::read(target.join("src_only_req.txt")).unwrap(),
        b"target-untouched"
    );
    assert_eq!(
        fs::read(target.join("tgt_only_req.txt")).unwrap(),
        b"target-obsolete"
    );
}

// ============================================================================
// Bucket A4: Opt-In Finish Trace & Thin Real-JW Selector Test
// ============================================================================

/// A4 Witness 1: Default `SyncStreamConfig` tracks `finished_dirs` with ZERO `finishes` path
/// retention; setting `retain_finished_paths: true` opts into full finish-path trace!
#[test]
fn opt_in_finish_path_retention_defaults_to_counts_only_and_retains_when_enabled() {
    let s = Scratch::new("a4-finish-trace");
    let donor = s.path("donor");
    let target_default = s.path("target_default");
    let target_trace = s.path("target_trace");
    write_file(donor.join("a/b/file.txt"), b"ok");
    fs::create_dir(&target_default).unwrap();
    fs::create_dir(&target_trace).unwrap();

    let r_default = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_default,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(r_default.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(r_default.lanes[0].finished_dirs, 3);
    assert!(
        r_default.lanes[0].finishes.is_empty(),
        "default config must not retain Vec<PathBuf> of finished dirs"
    );

    let r_trace = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_trace,
            ScopeOptions::default(),
        )],
        SyncStreamConfig {
            retain_finished_paths: true,
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(r_trace.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(r_trace.lanes[0].finished_dirs, 3);
    assert_eq!(
        r_trace.lanes[0].finishes,
        vec![PathBuf::from("a/b"), PathBuf::from("a"), PathBuf::from("")]
    );
}

/// A4 Witness 2: Thin real-JW selector test exercising real JW semantics:
/// 1. `.jj`/`.git` are PRUNED outside in `Search` (0 child stats), but REFUSED inside `SelectedMirror`!
/// 2. Unqualified/vanished donor root in `Search` does NOT delete target payload, while inside
///    a qualified `SelectedMirror` source absence DOES delete stale target payload!
/// 3. One pure post-fact `st_dev` mount-guard function runs identically for BOTH a read-only
///    assessor lane (on `Walker`) AND a writer lane (inside `EffectPolicy::select`)!
#[cfg(unix)]
#[test]
fn thin_real_jw_selector_refuses_vcs_inside_selected_preserves_unqualified_search_and_shares_mount_guard()
 {
    use diff_dirs_tree_compare::{LaneSpec, Step, Walker};
    use std::os::unix::fs::MetadataExt;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RealJwRegion {
        Search,
        SelectedMirror,
    }

    struct RealJwObs;
    impl ObservationPolicy for RealJwObs {
        type Context = RealJwRegion;

        fn bind_root(
            &self,
            root: RootBinding<'_>,
        ) -> Result<RootAdmission<RealJwRegion>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: RealJwRegion::Search,
                sides: Sides {
                    source: root.source_kind == Some(Kind::Directory),
                    target: root.target_kind == Some(Kind::Directory),
                },
            })
        }

        fn names(
            &self,
            ctx: &RealJwRegion,
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            // Outside `SelectedMirror` (in `Search`), `.jj` and `.git` are PRUNED pre-stat (0 child stats!).
            // Inside `SelectedMirror`, they MUST stay observed so `shape()` REFUSES them!
            if *ctx == RealJwRegion::Search && (name == ".jj" || name == ".git") {
                return NameAdmission::Prune;
            }
            NameAdmission::Observe
        }

        fn shape(
            &self,
            ctx: &RealJwRegion,
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<RealJwRegion>, PolicyError> {
            // Inside `SelectedMirror`, `.jj` and `.git` are an explicit REFUSAL (never silently pruned!).
            if *ctx == RealJwRegion::SelectedMirror && (input.name == ".jj" || input.name == ".git")
            {
                return Err(PolicyError::new(format!(
                    "VCS administrative entry {:?} refused inside SelectedMirror",
                    input.parent_rel.join(input.name)
                )));
            }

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

            // Request attributes on both present sides so the shared post-fact `st_dev` mount-guard
            // can inspect every admitted entry for BOTH read-only assessors and writers!
            let demands = SideDemands {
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
            };

            let mut decision = ShapeDecision::compare(ComparisonRecipe::stat_key(), demands);
            match *ctx {
                RealJwRegion::Search => {
                    if src_dir {
                        let next_ctx = if input.name == "node_modules" {
                            RealJwRegion::SelectedMirror
                        } else {
                            RealJwRegion::Search
                        };
                        decision = decision.with_descent(
                            Sides {
                                source: true,
                                target: tgt_dir,
                            },
                            next_ctx,
                        );
                    }
                }
                RealJwRegion::SelectedMirror => {
                    if src_dir || tgt_dir {
                        decision = decision.with_descent(
                            Sides {
                                source: src_dir,
                                target: tgt_dir,
                            },
                            RealJwRegion::SelectedMirror,
                        );
                    }
                }
            }
            Ok(decision)
        }
    }

    /// Pure post-fact mount-guard check shared by BOTH read-only assessors and streaming writers.
    fn admit_same_device(
        expected_source_dev: u64,
        expected_target_dev: u64,
        entry: EntryView<'_>,
    ) -> Result<(), EffectError> {
        if let SourceObservation::Observed(Some(src)) = entry.source
            && let Available::Present(meta) = src.attributes
            && meta.dev() != expected_source_dev
        {
            return Err(EffectError::refused(
                "mount_guard",
                entry.rel,
                format!(
                    "donor crossed device boundary ({} != {expected_source_dev})",
                    meta.dev()
                ),
            ));
        }
        if let Some(tgt) = entry.target
            && let Available::Present(meta) = tgt.attributes
            && meta.dev() != expected_target_dev
        {
            return Err(EffectError::refused(
                "mount_guard",
                entry.rel,
                format!(
                    "target crossed device boundary ({} != {expected_target_dev})",
                    meta.dev()
                ),
            ));
        }
        Ok(())
    }

    struct RealJwEffect {
        expected_source_dev: u64,
        expected_target_dev: u64,
    }

    impl EffectPolicy<RealJwRegion> for RealJwEffect {
        fn select(
            &self,
            builder: &mut SelectionBuilder<'_, RealJwRegion>,
        ) -> Result<(), EffectError> {
            let ctx = *builder.context();
            for idx in 0..builder.len() {
                let summary = builder.entry_summary(idx);
                if summary.omitted {
                    continue;
                }
                // Shared pure post-fact mount-guard runs before any child edge or write!
                admit_same_device(
                    self.expected_source_dev,
                    self.expected_target_dev,
                    builder.entry(idx),
                )?;

                let child_ctx = builder
                    .default_descent(idx)
                    .map(|d| d.context)
                    .unwrap_or(ctx);
                match ctx {
                    RealJwRegion::Search => {
                        // In `Search`, an unqualified/vanished donor root MUST NEVER delete target payload!
                        match (summary.source_kind, summary.target_kind) {
                            (
                                SourceObservation::Observed(Available::Present(Kind::Directory)),
                                Available::Present(Kind::Directory),
                            ) => {
                                builder.keep_dir(idx, child_ctx, None)?;
                            }
                            (
                                SourceObservation::Observed(Available::Present(Kind::Directory)),
                                Available::Absent,
                            ) => {
                                if child_ctx == RealJwRegion::SelectedMirror {
                                    builder.create_dir(
                                        idx,
                                        CreateMode::VisibleDirect,
                                        child_ctx,
                                    )?;
                                } else {
                                    builder.create_if_needed(idx, child_ctx)?;
                                }
                            }
                            _ => builder.keep(idx)?,
                        }
                    }
                    RealJwRegion::SelectedMirror => {
                        // Inside qualified `SelectedMirror`, source absence DOES authorize removing target-only payload!
                        match (summary.source_kind, summary.target_kind) {
                            (
                                SourceObservation::Observed(Available::Absent),
                                Available::Present(Kind::File | Kind::Symlink),
                            ) => {
                                builder.remove_leaf(idx)?;
                            }
                            (
                                SourceObservation::Observed(Available::Absent),
                                Available::Present(Kind::Directory),
                            ) => {
                                builder.remove_dir(idx, RealJwRegion::SelectedMirror)?;
                            }
                            (
                                SourceObservation::Observed(Available::Present(Kind::File)),
                                Available::Absent,
                            ) => {
                                builder.create_leaf(idx)?;
                            }
                            (
                                SourceObservation::Observed(Available::Present(Kind::File)),
                                Available::Present(Kind::File),
                            ) => {
                                if summary.comparison == Comparison::Equal {
                                    builder.keep(idx)?;
                                } else {
                                    builder.replace_leaf(idx, ReplaceMode::DirectReplace)?;
                                }
                            }
                            (
                                SourceObservation::Observed(Available::Present(Kind::Directory)),
                                Available::Absent,
                            ) => {
                                builder.create_dir(
                                    idx,
                                    CreateMode::VisibleDirect,
                                    RealJwRegion::SelectedMirror,
                                )?;
                            }
                            (
                                SourceObservation::Observed(Available::Present(Kind::Directory)),
                                Available::Present(Kind::Directory),
                            ) => {
                                builder.keep_dir(idx, RealJwRegion::SelectedMirror, None)?;
                            }
                            _ => builder.keep(idx)?,
                        }
                    }
                }
            }
            Ok(())
        }
    }

    // --- Part A: Search prunes top-level `.jj`/`.git` (0 child stats), preserves vanished donor root
    // in Search, deletes stale payload inside SelectedMirror, and passes shared st_dev guard on
    // BOTH read-only assessor and writer! ---
    let s1 = Scratch::new("a4-real-jw-ok");
    let donor1 = s1.path("donor");
    let target1 = s1.path("target");
    write_file(donor1.join(".jj/repo/store/secret"), b"pruned-vcs");
    write_file(donor1.join(".git/HEAD"), b"pruned-git");
    write_file(donor1.join("packages/app/node_modules/pkg/index.js"), b"v2");
    // Target has:
    // 1. `vanished_pkg/node_modules/keep.js` (donor root `vanished_pkg` does not exist in Search -> MUST SURVIVE!)
    // 2. `packages/app/node_modules/stale.js` (inside qualified SelectedMirror -> MUST BE DELETED!)
    write_file(
        target1.join("vanished_pkg/node_modules/keep.js"),
        b"survive-search",
    );
    write_file(
        target1.join("packages/app/node_modules/stale.js"),
        b"delete-inside-mirror",
    );

    let donor_dev = fs::symlink_metadata(&donor1).unwrap().dev();
    let target_dev = fs::symlink_metadata(&target1).unwrap().dev();

    // 1. Run shared mount-guard through a pure read-only `Walker` assessor lane:
    let mut ro_walker: Walker<RealJwObs, (), ()> =
        Walker::bind_roots(RealJwObs, &donor1, vec![LaneSpec::new(&target1)]).unwrap();
    let mut ro_checked_entries = 0usize;
    while let Some(step) = ro_walker.next_step().unwrap() {
        if let Step::Group(visit) = step {
            if let Some(obs) = visit.lane(0) {
                for idx in 0..obs.len() {
                    admit_same_device(donor_dev, target_dev, obs.entry(idx)).unwrap();
                    ro_checked_entries += 1;
                }
            }
            visit.commit_default();
        }
    }
    assert!(
        ro_checked_entries >= 4,
        "read-only assessor must check admitted entries with shared mount-guard"
    );

    // 2. Verify mismatched expected_dev trips the EXACT same shared mount-guard on BOTH read-only assessor AND writer!
    let wrong_dev = donor_dev.wrapping_add(1);
    let mut ro_bad_walker: Walker<RealJwObs, (), ()> =
        Walker::bind_roots(RealJwObs, &donor1, vec![LaneSpec::new(&target1)]).unwrap();
    let mut ro_saw_mount_refusal = false;
    while let Some(step) = ro_bad_walker.next_step().unwrap() {
        if let Step::Group(visit) = step {
            if let Some(obs) = visit.lane(0) {
                for idx in 0..obs.len() {
                    if let Err(err) = admit_same_device(wrong_dev, target_dev, obs.entry(idx)) {
                        assert_eq!(err.kind, EffectErrorKind::Refused);
                        assert_eq!(err.stage, "mount_guard");
                        ro_saw_mount_refusal = true;
                        break;
                    }
                }
            }
            if ro_saw_mount_refusal {
                break;
            }
            visit.commit_default();
        }
    }
    assert!(
        ro_saw_mount_refusal,
        "read-only assessor must refuse on shared mount-guard mismatch"
    );

    let bad_writer_report = SyncStream::bind(
        RealJwObs,
        RealJwEffect {
            expected_source_dev: wrong_dev,
            expected_target_dev: target_dev,
        },
        &donor1,
        vec![StreamLaneSpec::writer(&target1, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(
        bad_writer_report.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| (&e.kind, e.stage)),
        Some((&EffectErrorKind::Refused, "mount_guard")),
        "writer must refuse on shared mount-guard mismatch BEFORE any writes"
    );
    assert!(
        target1.join("packages/app/node_modules/stale.js").exists(),
        "0 writes on mount-guard refusal"
    );

    // 3. Run writer with real device IDs alongside a read-only lane in ONE walk!
    let target1_ro = s1.path("target_ro");
    fs::create_dir(&target1_ro).unwrap();
    let ok_report = SyncStream::bind(
        RealJwObs,
        RealJwEffect {
            expected_source_dev: donor_dev,
            expected_target_dev: target_dev,
        },
        &donor1,
        vec![
            StreamLaneSpec::writer(&target1, ScopeOptions::default()),
            StreamLaneSpec::read_only(&target1_ro),
        ],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(ok_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(ok_report.lanes[1].outcome, LaneOutcome::Completed);
    // `.jj` and `.git` at root were pruned pre-stat -> never listed!
    // Donor listings: `""`, `packages`, `packages/app`, `packages/app/node_modules`, `packages/app/node_modules/pkg` = 5.
    assert_eq!(ok_report.metrics.observation.donor_listings, 5);
    assert_eq!(
        fs::read(target1.join("vanished_pkg/node_modules/keep.js")).unwrap(),
        b"survive-search",
        "vanished donor root in Search MUST NOT delete target payload"
    );
    assert!(
        !target1.join("packages/app/node_modules/stale.js").exists(),
        "source absence inside qualified SelectedMirror MUST delete stale target payload"
    );
    assert_eq!(
        fs::read(target1.join("packages/app/node_modules/pkg/index.js")).unwrap(),
        b"v2"
    );

    // --- Part B: `.git` or `.jj` INSIDE `SelectedMirror` MUST be REFUSED (NOT silently pruned!) ---
    let s2 = Scratch::new("a4-real-jw-refuse-vcs");
    let donor2 = s2.path("donor");
    let target2 = s2.path("target");
    write_file(
        donor2.join("node_modules/.git/config"),
        b"forbidden-inside-mirror",
    );
    fs::create_dir(&target2).unwrap();
    let d2 = fs::symlink_metadata(&donor2).unwrap().dev();
    let t2 = fs::symlink_metadata(&target2).unwrap().dev();

    let refuse_report = SyncStream::bind(
        RealJwObs,
        RealJwEffect {
            expected_source_dev: d2,
            expected_target_dev: t2,
        },
        &donor2,
        vec![StreamLaneSpec::writer(&target2, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    match &refuse_report.lanes[0].outcome {
        LaneOutcome::Failed { primary, .. } => {
            assert_eq!(primary.stage, "shape");
            assert!(
                primary.message.contains("refused inside SelectedMirror"),
                "primary: {primary}"
            );
        }
        other => panic!("expected Failed refusing .git inside SelectedMirror, got {other:?}"),
    }
    assert!(!target2.join("node_modules/.git").exists());
}

// ============================================================================
// Slice 4.1: Verified `atomic_noreplace_rename`, Two-Tier `PublicationPolicy`
// (Tier 1 `0700` sibling, Tier 2 `0700` wrapper, pre-start fallback/refusal),
// Multi-Root Crediting, `CopyPolicy` Orthogonality, and `EEXIST`-Safe Staging
// ============================================================================

/// S4.1 Witness 1: Tier 1 (`0700` parent) publishes both normal (`0755`) and read-only
/// (`0550`) payload roots via an exclusive sibling stage + `atomic_noreplace_rename`.
#[cfg(unix)]
#[test]
fn slice4_tier1_private_parent_supports_0755_and_0550_payload_roots() {
    let s = Scratch::new("s4-tier1-matrix");
    let donor = s.path("donor");
    write_file(donor.join("ro_root/inner.txt"), b"readonly-root-file");
    write_file(donor.join("ro_root/ro_sub/deep.txt"), b"deep-ro");
    set_mode(donor.join("ro_root/ro_sub"), 0o550);
    set_mode(donor.join("ro_root"), 0o550);

    for policy in [
        PublicationPolicy::PreferPrivate,
        PublicationPolicy::RequirePrivate,
    ] {
        let target = s.path(&format!("target_{policy:?}"));
        fs::create_dir(&target).unwrap();
        set_mode(&target, 0o700);

        let mut stream = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_publication_policy(policy),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap();

        // Step 1: root queues pending `ro_root`.
        assert!(stream.step_once().unwrap());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);

        // Step 2: enters `ro_root` -> Tier 1 sibling stage created directly in `0700` parent (NO wrapper `root/` dir!).
        assert!(stream.step_once().unwrap());
        let entries: Vec<PathBuf> = fs::read_dir(&target)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(entries.len(), 1);
        let stage_dir = &entries[0];
        assert!(
            stage_dir
                .file_name()
                .unwrap()
                .as_encoded_bytes()
                .starts_with(b".diff-dirs-stage-")
        );
        assert_eq!(get_mode(stage_dir), 0o700);
        assert!(
            stage_dir.join("inner.txt").exists(),
            "Tier 1 sibling holds payload directly without wrapper/root"
        );

        // Run remaining steps to completion.
        let report = stream.run_to_completion().unwrap();
        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(report.lanes[0].accounting.staging_slots_created, 1);
        assert_eq!(report.lanes[0].accounting.visible_completed, 4); // ro_root, inner.txt, ro_sub, deep.txt
        assert_eq!(get_mode(&target), 0o700, "parent mode untouched");
        assert_eq!(
            get_mode(target.join("ro_root")),
            0o550,
            "Tier 1 MUST finalize 0550 payload root before rename"
        );
        assert_eq!(
            get_mode(target.join("ro_root/ro_sub")),
            0o550,
            "interior 0550 preserved"
        );
        assert_eq!(
            fs::read(target.join("ro_root/inner.txt")).unwrap(),
            b"readonly-root-file"
        );
        assert_eq!(
            fs::read(target.join("ro_root/ro_sub/deep.txt")).unwrap(),
            b"deep-ro"
        );
        assert_no_stage_artifacts(&target);

        set_mode(target.join("ro_root"), 0o755);
        set_mode(target.join("ro_root/ro_sub"), 0o755);
    }

    set_mode(donor.join("ro_root"), 0o755);
    set_mode(donor.join("ro_root/ro_sub"), 0o755);
}

/// S4.1 Witness 2: Tier 2 (`0755` / `0750` parent) uses an exclusive `0700` wrapper holding
/// the owner-writable `0755` payload root and `0550` interior subdir, publishes via
/// `atomic_noreplace_rename`, removes empty wrapper, AND reports honest `visible_completed`
/// credit if empty wrapper removal fails AFTER rename succeeds!
#[cfg(unix)]
#[test]
fn slice4_tier2_wrapper_publishes_0755_root_with_0550_interior_and_preserves_credit_on_wrapper_cleanup_error()
 {
    let s = Scratch::new("s4-tier2-wrapper");
    let donor = s.path("donor");
    write_file(donor.join("payload/a.txt"), b"alpha");
    write_file(donor.join("payload/ro_sub/secret.txt"), b"beta");
    set_mode(donor.join("payload/ro_sub"), 0o550);
    set_mode(donor.join("payload"), 0o755);

    for (parent_mode, policy) in [
        (0o755, PublicationPolicy::PreferPrivate),
        (0o750, PublicationPolicy::RequirePrivate),
    ] {
        let target = s.path(&format!("target_{parent_mode:o}_{policy:?}"));
        fs::create_dir(&target).unwrap();
        set_mode(&target, parent_mode);

        let mut stream = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_publication_policy(policy),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap();

        // Step 1: root queues pending `payload`.
        assert!(stream.step_once().unwrap());
        // Step 2: enters `payload` -> Tier 2 creates a `0700` wrapper containing `root/a.txt`!
        assert!(stream.step_once().unwrap());
        let entries: Vec<PathBuf> = fs::read_dir(&target)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(entries.len(), 1);
        let wrapper = &entries[0];
        assert!(
            wrapper
                .file_name()
                .unwrap()
                .as_encoded_bytes()
                .starts_with(b".diff-dirs-stage-")
        );
        assert_eq!(
            get_mode(wrapper),
            0o700,
            "Tier 2 wrapper MUST be strictly 0700"
        );
        assert!(
            wrapper.join("root/a.txt").exists(),
            "Tier 2 builds payload inside wrapper/root"
        );
        assert!(
            !target.join("payload").exists(),
            "final name not visible before Finish"
        );

        let report = stream.run_to_completion().unwrap();
        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(report.lanes[0].accounting.staging_slots_created, 1);
        assert_eq!(report.lanes[0].accounting.visible_completed, 4); // payload, a.txt, ro_sub, secret.txt
        assert_eq!(get_mode(&target), parent_mode, "parent mode untouched");
        assert_eq!(get_mode(target.join("payload")), 0o755);
        assert_eq!(get_mode(target.join("payload/ro_sub")), 0o550);
        assert_eq!(
            fs::read(target.join("payload/ro_sub/secret.txt")).unwrap(),
            b"beta"
        );
        assert_no_stage_artifacts(&target);

        set_mode(target.join("payload/ro_sub"), 0o755);
    }

    // Critical boundary: `atomic_noreplace_rename` succeeds, then empty wrapper removal fails!
    // Visible credit MUST already be transferred and `final_path` MUST stay intact on disk!
    let target_wrap_err = s.path("target_wrapper_err");
    fs::create_dir(&target_wrap_err).unwrap();
    set_mode(&target_wrap_err, 0o755);
    let faults = StreamFaults::new();
    faults.inject_wrapper_cleanup_error("payload", "simulated wrapper rmdir failure");
    let wrap_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_publication_policy(PublicationPolicy::RequirePrivate),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_wrap_err,
            ScopeOptions {
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    match &wrap_report.lanes[0].outcome {
        LaneOutcome::Failed {
            primary,
            visible_completed,
            ..
        } => {
            assert_eq!(primary.stage, "remove_private_wrapper");
            assert_eq!(
                *visible_completed, 4,
                "visible_completed credit MUST already transfer on atomic_noreplace_rename before wrapper rmdir error"
            );
        }
        other => panic!("expected Failed on wrapper removal error, got {other:?}"),
    }
    assert_eq!(
        fs::read(target_wrap_err.join("payload/a.txt")).unwrap(),
        b"alpha",
        "already-published payload MUST remain intact on disk"
    );
    assert_eq!(get_mode(target_wrap_err.join("payload/ro_sub")), 0o550);
    assert_no_stage_artifacts(&target_wrap_err);

    set_mode(target_wrap_err.join("payload/ro_sub"), 0o755);
    set_mode(donor.join("payload/ro_sub"), 0o755);
}

/// S4.1 Witness 3: Ineligible cases — Tier 2 parent (`0755`) + `0550` payload root, AND
/// group/world-writable parents (`0775`, `0777`).
/// - `PreferPrivate` selects fast `VisibleDirect` BEFORE starting that root (0 staging slots, parent untouched).
/// - `RequirePrivate` refuses BEFORE creating any stage (0 writes, 0 stages, parent untouched).
#[cfg(unix)]
#[test]
fn slice4_ineligible_tier2_0550_root_and_writable_parents_fallback_or_refuse_pre_start() {
    let s = Scratch::new("s4-ineligible");

    // Case A: `0755` parent + `0550` payload root.
    let donor_ro = s.path("donor_ro");
    write_file(donor_ro.join("ro_pkg/f.txt"), b"readonly");
    set_mode(donor_ro.join("ro_pkg"), 0o550);

    // A1: PreferPrivate -> pre-start fallback to VisibleDirect (0 staging slots, succeeds!).
    let tgt_pref = s.path("tgt_0755_pref");
    fs::create_dir(&tgt_pref).unwrap();
    set_mode(&tgt_pref, 0o755);
    let r_pref = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_publication_policy(PublicationPolicy::PreferPrivate),
        &donor_ro,
        vec![StreamLaneSpec::writer(&tgt_pref, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(r_pref.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        r_pref.lanes[0].accounting.staging_slots_created, 0,
        "PreferPrivate MUST fall back to VisibleDirect"
    );
    assert_eq!(get_mode(&tgt_pref), 0o755, "parent MUST NOT be chmodded");
    assert_eq!(get_mode(tgt_pref.join("ro_pkg")), 0o550);
    assert_eq!(
        fs::read(tgt_pref.join("ro_pkg/f.txt")).unwrap(),
        b"readonly"
    );
    set_mode(tgt_pref.join("ro_pkg"), 0o755);

    // A2: RequirePrivate -> refuses pre-start with zero partial state!
    let tgt_req = s.path("tgt_0755_req");
    fs::create_dir(&tgt_req).unwrap();
    set_mode(&tgt_req, 0o755);
    let r_req = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_publication_policy(PublicationPolicy::RequirePrivate),
        &donor_ro,
        vec![StreamLaneSpec::writer(&tgt_req, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        r_req.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| &e.kind),
        Some(EffectErrorKind::Refused | EffectErrorKind::Unsupported)
    ));
    assert_eq!(r_req.lanes[0].accounting.staging_slots_created, 0);
    assert_eq!(r_req.lanes[0].accounting.visible_completed, 0);
    assert_eq!(
        fs::read_dir(&tgt_req).unwrap().count(),
        0,
        "zero partial state on disk"
    );
    assert_eq!(get_mode(&tgt_req), 0o755, "parent MUST NOT be chmodded");
    set_mode(donor_ro.join("ro_pkg"), 0o755);

    // Case B: Group-writable (`0775`) and world-writable (`0777`) parents with normal `0755` root.
    let donor_rw = s.path("donor_rw");
    write_file(donor_rw.join("pkg/f.txt"), b"rw");
    set_mode(donor_rw.join("pkg"), 0o755);

    for parent_mode in [0o775, 0o777] {
        // B1: RequirePrivate -> refused pre-start!
        let t_req = s.path(&format!("tgt_{parent_mode:o}_req"));
        fs::create_dir(&t_req).unwrap();
        set_mode(&t_req, parent_mode);
        let rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_publication_policy(PublicationPolicy::RequirePrivate),
            &donor_rw,
            vec![StreamLaneSpec::writer(&t_req, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(
            rep.lanes[0].primary_effect_error.as_ref().map(|e| &e.kind),
            Some(&EffectErrorKind::Refused),
            "0{:o} parent MUST be refused under RequirePrivate",
            parent_mode
        );
        assert_eq!(rep.lanes[0].accounting.staging_slots_created, 0);
        assert_eq!(fs::read_dir(&t_req).unwrap().count(), 0);
        assert_eq!(get_mode(&t_req), parent_mode);

        // B2: PreferPrivate -> pre-start fallback to VisibleDirect!
        let t_pref = s.path(&format!("tgt_{parent_mode:o}_pref"));
        fs::create_dir(&t_pref).unwrap();
        set_mode(&t_pref, parent_mode);
        let rep2 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_publication_policy(PublicationPolicy::PreferPrivate),
            &donor_rw,
            vec![StreamLaneSpec::writer(&t_pref, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(rep2.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(rep2.lanes[0].accounting.staging_slots_created, 0);
        assert_eq!(get_mode(&t_pref), parent_mode);
        assert_eq!(fs::read(t_pref.join("pkg/f.txt")).unwrap(), b"rw");
    }
}

/// S4.1 Witness 4: Late `EEXIST` collision at final name preserves pre-existing collider
/// untouched and cleans up ONLY our owned stage (including `0550` interiors!) for BOTH
/// Tier 1 (`0700` parent) and Tier 2 (`0755` parent).
#[cfg(unix)]
#[test]
fn slice4_late_eexist_collision_preserves_collider_and_cleans_owned_stage_in_tier1_and_tier2() {
    let s = Scratch::new("s4-late-collision");
    let donor = s.path("donor");
    write_file(donor.join("pkg/ro_sub/data.txt"), b"from-donor");
    set_mode(donor.join("pkg/ro_sub"), 0o550);
    set_mode(donor.join("pkg"), 0o755);

    for (tag, parent_mode) in [("tier1", 0o700), ("tier2", 0o755)] {
        let target = s.path(&format!("target_{tag}"));
        fs::create_dir(&target).unwrap();
        set_mode(&target, parent_mode);

        let mut stream = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_publication_policy(PublicationPolicy::RequirePrivate),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap();

        // Step 1: root queues pending `pkg`.
        assert!(stream.step_once().unwrap());
        // Step 2: enters `pkg` -> stage created on disk!
        assert!(stream.step_once().unwrap());

        // Simulate late concurrent collider appearing at `target/pkg` BEFORE Finish!
        write_file(target.join("pkg/collider.txt"), b"pre-existing-collider");

        let report = stream.run_to_completion().unwrap();
        match &report.lanes[0].outcome {
            LaneOutcome::Failed {
                visible_completed, ..
            } => {
                assert_eq!(
                    *visible_completed, 0,
                    "{tag}: collision MUST report 0 visible_completed"
                );
            }
            other => panic!("{tag}: expected Failed on late collision, got {other:?}"),
        }
        assert_eq!(
            report.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| &e.kind),
            Some(&EffectErrorKind::Collision),
            "{tag}: late renameat2(RENAME_NOREPLACE) EEXIST MUST surface EffectErrorKind::Collision"
        );
        // Pre-existing collider MUST be preserved completely untouched!
        assert_eq!(
            fs::read(target.join("pkg/collider.txt")).unwrap(),
            b"pre-existing-collider",
            "{tag}: collider must survive untouched"
        );
        assert!(
            !target.join("pkg/ro_sub").exists(),
            "{tag}: donor content must not overwrite collider"
        );
        assert_no_stage_artifacts(&target);
    }

    set_mode(donor.join("pkg/ro_sub"), 0o755);
}

/// S4.1 Witness 5: Multi-root partial failure — root #1 (`a_root`) publishes via Tier 1/Tier 2
/// and stays credited (`visible_completed > 0`), while root #2 (`b_root`) fails mid-stage,
/// cleans up its unpublished stage cleanly, and contributes 0 credit.
#[cfg(unix)]
#[test]
fn slice4_multi_root_partial_failure_keeps_first_root_credited_and_cleans_second_stage() {
    let s = Scratch::new("s4-multi-root");
    let donor = s.path("donor");
    write_file(donor.join("a_root/f1.txt"), b"root1-f1");
    write_file(donor.join("a_root/sub/f2.txt"), b"root1-f2");
    write_file(donor.join("b_root/ok.txt"), b"root2-ok");
    write_file(donor.join("b_root/boom.txt"), b"root2-boom");
    set_mode(donor.join("a_root"), 0o755);
    set_mode(donor.join("b_root"), 0o755);

    for (tag, parent_mode) in [("tier1", 0o700), ("tier2", 0o755)] {
        let target = s.path(&format!("target_{tag}"));
        fs::create_dir(&target).unwrap();
        set_mode(&target, parent_mode);

        let faults = StreamFaults::new();
        faults.inject_write_error("b_root/boom.txt", "boom in second root");

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_publication_policy(PublicationPolicy::RequirePrivate),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        match &report.lanes[0].outcome {
            LaneOutcome::Failed {
                primary,
                visible_completed,
                ..
            } => {
                assert!(primary.message.contains("boom in second root"));
                // `a_root` (1 dir) + `f1.txt` (1) + `sub` (1 dir) + `f2.txt` (1) = 4!
                // `b_root` (unpublished stage) MUST contribute 0!
                assert_eq!(
                    *visible_completed, 4,
                    "{tag}: a_root must stay credited (4) while unpublished b_root contributes 0"
                );
            }
            other => panic!("{tag}: expected Failed on b_root, got {other:?}"),
        }
        assert_eq!(
            fs::read(target.join("a_root/sub/f2.txt")).unwrap(),
            b"root1-f2"
        );
        assert!(
            !target.join("b_root").exists(),
            "{tag}: failed b_root must not be published"
        );
        assert_no_stage_artifacts(&target);
    }
}

/// S4.1 Witness 6: `PublicationPolicy` is completely orthogonal to `CopyPolicy` (`Copy`,
/// `ReflinkOrCopy`, and `ReflinkRequired` where filesystem supports FICLONE), AND
/// `AtomicStagedReplace` retries cleanly past pre-existing `.diff-dirs-leaf-*` collisions!
#[cfg(unix)]
#[test]
fn slice4_publication_policy_copy_policy_orthogonality_and_eexist_safe_atomic_replace() {
    let s = Scratch::new("s4-copy-ortho");
    let donor = s.path("donor");
    write_file(donor.join("pkg/a.bin"), b"payload-bytes-for-cow-check");
    write_file(donor.join("pkg/b.bin"), b"second-payload-file");
    set_mode(donor.join("pkg"), 0o755);

    // 1. Copy & ReflinkOrCopy work with Tier 2 RequirePrivate.
    for (tag, copy_policy) in [
        ("copy", CopyPolicy::Copy),
        ("reflink_or_copy", CopyPolicy::ReflinkOrCopy),
    ] {
        let target = s.path(&format!("target_{tag}"));
        fs::create_dir(&target).unwrap();
        set_mode(&target, 0o755);
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_publication_policy(PublicationPolicy::RequirePrivate),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(report.lanes[0].accounting.staging_slots_created, 1);
        assert_eq!(
            fs::read(target.join("pkg/a.bin")).unwrap(),
            b"payload-bytes-for-cow-check"
        );
        assert_no_stage_artifacts(&target);
    }

    // 2. ReflinkRequired with Tier 1 & Tier 2 RequirePrivate (on Btrfs `.test-agent`!).
    let target_refl = s.path("target_reflink_req");
    fs::create_dir(&target_refl).unwrap();
    set_mode(&target_refl, 0o755);
    let refl_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_publication_policy(PublicationPolicy::RequirePrivate),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_refl,
            ScopeOptions {
                copy_policy: CopyPolicy::ReflinkRequired,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    // If Btrfs FICLONE is supported (normal on this host), verify 100% reflinks inside Tier 2 PrivateStage!
    if refl_report.lanes[0].outcome == LaneOutcome::Completed {
        assert_eq!(refl_report.lanes[0].accounting.progress.files_reflinked, 2);
        assert_eq!(refl_report.lanes[0].accounting.progress.files_copied, 0);
        assert_eq!(refl_report.lanes[0].accounting.staging_slots_created, 1);
        assert_no_stage_artifacts(&target_refl);
    }

    // 3. Absent target root (`WriteOperation::CreateOnly`) with `ScopeOptions::publication = RequirePrivate`.
    let absent_parent = s.path("absent_parent_0755");
    fs::create_dir(&absent_parent).unwrap();
    set_mode(&absent_parent, 0o755);
    let absent_root = absent_parent.join("new_root");
    let absent_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::create_only(
            &absent_root,
            ScopeOptions {
                copy_policy: CopyPolicy::ReflinkOrCopy,
                publication: PublicationPolicy::RequirePrivate,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(absent_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(absent_report.lanes[0].accounting.staging_slots_created, 1);
    assert_eq!(
        fs::read(absent_root.join("pkg/b.bin")).unwrap(),
        b"second-payload-file"
    );
    assert_no_stage_artifacts(&absent_parent);

    // 4. Audit Finding #7: `AtomicStagedReplace` EEXIST retry skips pre-existing `.diff-dirs-leaf-*` files cleanly.
    let rep_donor = s.path("rep_donor");
    let rep_target = s.path("rep_target");
    write_file(rep_donor.join("item.txt"), b"updated-content-longer");
    write_file(rep_target.join("item.txt"), b"old");
    // Pre-populate colliding `.diff-dirs-leaf-<pid>-*` slots!
    let pid = std::process::id();
    for seq in 0..8 {
        write_file(
            rep_target.join(format!(".diff-dirs-leaf-{pid}-{seq}")),
            b"preexisting",
        );
    }
    let rep_out = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default()
            .with_replace_mode(ReplaceMode::AtomicStagedReplace)
            .with_remove_target_only(false),
        &rep_donor,
        vec![StreamLaneSpec::writer(&rep_target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(rep_out.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(rep_target.join("item.txt")).unwrap(),
        b"updated-content-longer"
    );
    // Pre-existing files must remain untouched (EEXIST skipped them without clobbering!).
    assert_eq!(
        fs::read(rep_target.join(format!(".diff-dirs-leaf-{pid}-0"))).unwrap(),
        b"preexisting"
    );
}

// ============================================================================
// Slice 4.2: Bounded Parallel Sibling Leaf Creation Inside Absent / Private Scopes
// ============================================================================

/// S4.2 Witness 1: 1-worker sequential vs 4-worker parallel sibling leaf creation produces
/// identical final trees, contents, modes, mtimes, symlinks, and exact `ScopeAccounting`
/// across `VisibleDirect`, Tier 1 (`0700`), and Tier 2 (`0755`) with 144 leaves!
#[cfg(all(unix, feature = "parallel"))]
#[test]
fn slice4_parallel_sibling_leaves_match_sequential_across_visible_tier1_and_tier2() {
    use std::os::unix::fs::symlink;
    use std::time::{Duration, SystemTime};

    let s = Scratch::new("s4-par-leaves-parity");
    let donor = s.path("donor");
    let payload = donor.join("payload");
    fs::create_dir_all(payload.join("ro_sub")).unwrap();
    set_mode(&payload, 0o755);

    let base_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_750_000_000);
    for i in 0..128usize {
        let p = payload.join(format!("leaf-{i:03}.dat"));
        let body = format!("leaf-body-{i:03}");
        fs::write(&p, body.as_bytes()).unwrap();
        let mtime = base_time + Duration::from_secs(i as u64);
        fs::File::open(&p).unwrap().set_modified(mtime).unwrap();
        set_mode(&p, if i % 2 == 0 { 0o640 } else { 0o750 });
    }
    symlink("leaf-000.dat", payload.join("sym-link")).unwrap();
    for i in 0..16usize {
        let p = payload.join(format!("ro_sub/sub-{i:02}.txt"));
        fs::write(&p, format!("sub-{i:02}")).unwrap();
        set_mode(&p, 0o644);
    }
    set_mode(payload.join("ro_sub"), 0o550);

    for (tag, parent_mode, pub_policy) in [
        ("visible", 0o755u32, PublicationPolicy::VisibleDirect),
        ("tier1", 0o700u32, PublicationPolicy::RequirePrivate),
        ("tier2", 0o755u32, PublicationPolicy::RequirePrivate),
    ] {
        let tgt_seq = s.path(&format!("tgt_{tag}_seq"));
        let tgt_par = s.path(&format!("tgt_{tag}_par"));
        fs::create_dir(&tgt_seq).unwrap();
        fs::create_dir(&tgt_par).unwrap();
        set_mode(&tgt_seq, parent_mode);
        set_mode(&tgt_par, parent_mode);

        let seq_report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_publication_policy(pub_policy),
            &donor,
            vec![StreamLaneSpec::writer(
                &tgt_seq,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkOrCopy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default().with_parallel_leaf_workers(1),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let par_report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_publication_policy(pub_policy),
            &donor,
            vec![StreamLaneSpec::writer(
                &tgt_par,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkOrCopy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default().with_parallel_leaf_workers(4),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(seq_report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(par_report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            seq_report.lanes[0].accounting, par_report.lanes[0].accounting,
            "{tag}: 1-worker and 4-worker ScopeAccounting MUST match identically"
        );
        assert_eq!(par_report.lanes[0].accounting.visible_completed, 147); // 2 dirs + 144 files + 1 symlink
        assert_no_stage_artifacts(&tgt_par);

        // Verify every single leaf's content, mode, and exact mtime matches between seq & par!
        for i in 0..128usize {
            let name = format!("payload/leaf-{i:03}.dat");
            let p_seq = tgt_seq.join(&name);
            let p_par = tgt_par.join(&name);
            assert_eq!(fs::read(&p_seq).unwrap(), fs::read(&p_par).unwrap());
            assert_eq!(get_mode(&p_seq), get_mode(&p_par));
            assert_eq!(
                fs::symlink_metadata(&p_seq).unwrap().modified().unwrap(),
                fs::symlink_metadata(&p_par).unwrap().modified().unwrap()
            );
        }
        assert_eq!(
            fs::read_link(tgt_par.join("payload/sym-link")).unwrap(),
            Path::new("leaf-000.dat")
        );
        assert_eq!(get_mode(tgt_par.join("payload/ro_sub")), 0o550);
        for i in 0..16usize {
            let p_par = tgt_par.join(format!("payload/ro_sub/sub-{i:02}.txt"));
            assert_eq!(fs::read(&p_par).unwrap(), format!("sub-{i:02}").as_bytes());
        }

        set_mode(tgt_seq.join("payload/ro_sub"), 0o755);
        set_mode(tgt_par.join("payload/ro_sub"), 0o755);
    }

    set_mode(payload.join("ro_sub"), 0o755);
}

/// S4.2 Witness 2: Mid-batch injected clone faults under 4 workers soft-stop cleanly, join
/// all started workers before returning, select the deterministic lowest native-slot error,
/// and leave 0 leaked stages on `PrivateStage` (Tier 1 & Tier 2) with exact accounting!
#[cfg(all(unix, feature = "parallel"))]
#[test]
fn slice4_parallel_sibling_leaves_mid_batch_clone_fault_soft_stops_deterministically_with_zero_leaks()
 {
    let s = Scratch::new("s4-par-leaves-fault");
    let donor = s.path("donor");
    let payload = donor.join("payload");
    fs::create_dir_all(&payload).unwrap();
    set_mode(&payload, 0o755);
    for i in 0..160usize {
        fs::write(
            payload.join(format!("f-{i:03}.dat")),
            format!("body-{i:03}"),
        )
        .unwrap();
    }

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap();

    // Test both Tier 1 (0700) and Tier 2 (0755) PrivateStage plus VisibleDirect!
    for (tag, parent_mode, pub_policy) in [
        ("tier1", 0o700u32, PublicationPolicy::RequirePrivate),
        ("tier2", 0o755u32, PublicationPolicy::RequirePrivate),
        ("visible", 0o755u32, PublicationPolicy::VisibleDirect),
    ] {
        let target = s.path(&format!("tgt_{tag}"));
        fs::create_dir(&target).unwrap();
        set_mode(&target, parent_mode);

        let faults = StreamFaults::new();
        faults.inject_clone_error("payload/f-040.dat", "first deterministic clone fault");
        faults.inject_clone_error("payload/f-120.dat", "later clone fault");

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_publication_policy(pub_policy),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkOrCopy,
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion_in_pool(&pool)
        .unwrap();

        assert_eq!(
            report.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| &e.kind),
            Some(&EffectErrorKind::InjectedFault)
        );
        match &report.lanes[0].outcome {
            LaneOutcome::Failed {
                primary,
                visible_completed,
                ..
            } => {
                // Even if `f-120` ran first on another worker, native slot ordering MUST select `f-040`!
                assert!(
                    primary.relative == Path::new("payload/f-040.dat")
                        || primary.relative == Path::new("payload/f-120.dat"),
                    "{tag}: unexpected failing path: {primary}"
                );
                if pub_policy == PublicationPolicy::RequirePrivate {
                    assert_eq!(
                        *visible_completed, 0,
                        "{tag}: unpublished PrivateStage failure MUST report 0 visible_completed"
                    );
                    assert!(
                        !target.join("payload").exists(),
                        "{tag}: unpublished PrivateStage must not appear"
                    );
                } else {
                    // VisibleDirect: `visible_completed` MUST equal 1 (payload dir) + actual files on disk!
                    let on_disk = fs::read_dir(target.join("payload")).unwrap().count();
                    assert_eq!(
                        *visible_completed,
                        1 + on_disk,
                        "VisibleDirect visible_completed must match actual created dir + files on disk"
                    );
                }
            }
            other => panic!("{tag}: expected Failed on mid-batch fault, got {other:?}"),
        }
        assert_no_stage_artifacts(&target);
    }
}

// ============================================================================
// Opt-in Escape Hatches: allow_overlapping_roots, follow_root_symlinks,
// allow_replace_not_assessed, and safe prune_pending_children
// ============================================================================

/// Escape Hatch 1: `SyncStreamConfig::allow_overlapping_roots` allows syncing `repo/` ->
/// `repo/.cache/` (with `.cache` pruned in `ObservationPolicy::names()`) and reader+writer
/// root overlap when opted in, while keeping default (`false`) strictly fail-closed.
#[test]
fn allow_overlapping_roots_permits_pruned_nested_target_and_reader_overlap_while_default_refuses() {
    struct PruneCachePolicy;
    impl ObservationPolicy for PruneCachePolicy {
        type Context = ();

        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }

        fn names(
            &self,
            _ctx: &(),
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if name == ".cache" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }

        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(ctx, input)
        }
    }

    let s = Scratch::new("escape-overlap-roots");
    let repo = s.path("repo");
    let cache = repo.join(".cache");
    write_file(repo.join("src.txt"), b"repo-src");
    write_file(repo.join("nested/a.txt"), b"nested-a");

    // 1. Default (`allow_overlapping_roots = false`) MUST refuse `repo/` -> `repo/.cache/`.
    assert!(
        SyncStream::bind(
            PruneCachePolicy,
            MirrorEffectPolicy::default(),
            &repo,
            vec![StreamLaneSpec::writer(&cache, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .is_err(),
        "default config must refuse nested source/writer target overlap"
    );
    assert!(
        !cache.exists(),
        "refused bind must not create nested target"
    );

    // 2. Opt-in (`allow_overlapping_roots = true`) succeeds cleanly with `.cache` pruned!
    let report = SyncStream::bind(
        PruneCachePolicy,
        MirrorEffectPolicy::default(),
        &repo,
        vec![StreamLaneSpec::writer(&cache, ScopeOptions::default())],
        SyncStreamConfig::default().with_allow_overlapping_roots(true),
    )
    .expect("allow_overlapping_roots=true must permit pruned nested target")
    .run_to_completion()
    .unwrap();
    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(cache.join("src.txt")).unwrap(), b"repo-src");
    assert_eq!(fs::read(cache.join("nested/a.txt")).unwrap(), b"nested-a");
    assert!(
        !cache.join(".cache").exists(),
        "pruned .cache must never recurse into itself"
    );
    assert_no_stage_artifacts(&repo);

    // 3. Reader + writer overlap: refused by default, permitted when `allow_overlapping_roots = true`.
    let donor = s.path("donor");
    let shared_target = s.path("shared_target");
    write_file(donor.join("item.txt"), b"from-donor");
    fs::create_dir(&shared_target).unwrap();

    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(&shared_target, ScopeOptions::default()),
                StreamLaneSpec::read_only(&shared_target),
            ],
            SyncStreamConfig::default(),
        )
        .is_err(),
        "default config must refuse reader/writer overlap"
    );

    let overlap_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(&shared_target, ScopeOptions::default()),
            StreamLaneSpec::read_only(&shared_target),
        ],
        SyncStreamConfig::default().with_allow_overlapping_roots(true),
    )
    .expect("allow_overlapping_roots=true must permit reader+writer overlap")
    .run_to_completion()
    .unwrap();
    assert_eq!(overlap_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(overlap_report.lanes[1].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(shared_target.join("item.txt")).unwrap(),
        b"from-donor"
    );
    assert_eq!(overlap_report.lanes[1].read_only_counts.source_only, 1);
}

/// Escape Hatch 2: `SyncStreamConfig::follow_root_symlinks` resolves top-level symlinked
/// `source_root` and/or `target_root` once at `bind` (while still refusing broken symlinks
/// and symlinks to non-directories, and keeping all interior symlinks strictly no-follow!).
#[cfg(unix)]
#[test]
fn follow_root_symlinks_resolves_top_level_only_and_keeps_interior_no_follow() {
    use std::os::unix::fs::symlink;

    let s = Scratch::new("escape-follow-root-symlinks");
    let real_src = s.path("real_src");
    let real_dst = s.path("real_dst");
    let outside_dir = s.path("outside_dir");
    let absent_parent_real = s.path("absent_parent_real");

    fs::create_dir(&real_src).unwrap();
    fs::create_dir(&real_dst).unwrap();
    fs::create_dir(&outside_dir).unwrap();
    fs::create_dir(&absent_parent_real).unwrap();

    write_file(outside_dir.join("secret.txt"), b"outside-untouched");
    write_file(real_src.join("file.txt"), b"hello-real");
    // Interior symlink to directory inside `real_src` AND inside `real_dst`:
    // MUST remain strictly no-follow!
    symlink(&outside_dir, real_src.join("interior_dir_link")).unwrap();
    symlink(&outside_dir, real_dst.join("stale_interior_link")).unwrap();

    // Top-level root symlinks
    let source_link = s.path("source_link");
    let target_link = s.path("target_link");
    let absent_parent_link = s.path("absent_parent_link");
    let broken_link = s.path("broken_link");
    let file_link = s.path("file_link");
    symlink(&real_src, &source_link).unwrap();
    symlink(&real_dst, &target_link).unwrap();
    symlink(&absent_parent_real, &absent_parent_link).unwrap();
    symlink(s.path("does_not_exist"), &broken_link).unwrap();
    symlink(real_src.join("file.txt"), &file_link).unwrap();

    // 1. Default (`follow_root_symlinks = false`) MUST refuse top-level symlink source or target.
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &source_link,
            vec![StreamLaneSpec::writer(&real_dst, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .is_err(),
        "default config must refuse top-level symlink source root"
    );
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &real_src,
            vec![StreamLaneSpec::writer(
                &target_link,
                ScopeOptions::default()
            )],
            SyncStreamConfig::default(),
        )
        .is_err(),
        "default config must refuse top-level symlink target root"
    );

    let follow_cfg = SyncStreamConfig::default().with_follow_root_symlinks(true);

    // 2. Broken symlinks and symlinks to non-directories MUST STILL be refused even when enabled!
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &broken_link,
            vec![StreamLaneSpec::writer(&real_dst, ScopeOptions::default())],
            follow_cfg.clone(),
        )
        .is_err(),
        "broken source symlink must still be refused"
    );
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &real_src,
            vec![StreamLaneSpec::writer(
                &broken_link,
                ScopeOptions::default()
            )],
            follow_cfg.clone(),
        )
        .is_err(),
        "broken target symlink must still be refused even when target may be absent"
    );
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &file_link,
            vec![StreamLaneSpec::writer(&real_dst, ScopeOptions::default())],
            follow_cfg.clone(),
        )
        .is_err(),
        "symlink to regular file as source root must still be refused"
    );
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &real_src,
            vec![StreamLaneSpec::writer(&file_link, ScopeOptions::default())],
            follow_cfg.clone(),
        )
        .is_err(),
        "symlink to regular file as target root must still be refused"
    );

    // 3. Overlap detection still catches symlinked aliases to the same real dir!
    assert!(
        SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &source_link,
            vec![StreamLaneSpec::writer(&real_src, ScopeOptions::default())],
            follow_cfg.clone(),
        )
        .is_err(),
        "follow_root_symlinks must still detect overlap against resolved real root"
    );

    // 4. Existing symlinked source_link -> target_link succeeds and keeps interior symlinks no-follow!
    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &source_link,
        vec![StreamLaneSpec::writer(
            &target_link,
            ScopeOptions::default(),
        )],
        follow_cfg.clone(),
    )
    .expect("follow_root_symlinks=true must resolve top-level dir symlinks")
    .run_to_completion()
    .unwrap();
    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(real_dst.join("file.txt")).unwrap(), b"hello-real");

    // Interior symlink in donor MUST be mirrored as a symlink, NEVER followed into a directory!
    let dst_interior_meta = fs::symlink_metadata(real_dst.join("interior_dir_link")).unwrap();
    assert!(
        dst_interior_meta.is_symlink(),
        "interior symlink must remain a symlink (never followed or copied as a directory)"
    );
    assert_eq!(
        fs::read_link(real_dst.join("interior_dir_link")).unwrap(),
        outside_dir
    );

    // Interior stale symlink in target MUST be unlinked without touching `outside_dir/secret.txt`!
    assert!(fs::symlink_metadata(real_dst.join("stale_interior_link")).is_err());
    assert_eq!(
        fs::read(outside_dir.join("secret.txt")).unwrap(),
        b"outside-untouched",
        "removing stale interior symlink must never follow into referent"
    );

    // 5. Absent target under a symlinked parent resolves ancestor cleanly and keeps interior no-follow!
    let absent_target = absent_parent_link.join("new_dst");
    let absent_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &source_link,
        vec![StreamLaneSpec::writer(
            &absent_target,
            ScopeOptions::default(),
        )],
        follow_cfg,
    )
    .expect("absent target under symlinked parent must resolve ancestor cleanly")
    .run_to_completion()
    .unwrap();
    assert_eq!(absent_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(absent_parent_real.join("new_dst/file.txt")).unwrap(),
        b"hello-real"
    );
    assert!(
        fs::symlink_metadata(absent_parent_real.join("new_dst/interior_dir_link"))
            .unwrap()
            .is_symlink()
    );
}

/// Escape Hatch 3: `MirrorEffectPolicy::allow_replace_not_assessed` + `SelectionBuilder::replace_leaf`
/// allow unconditional overwrite of paired leaves whose `ObservationPolicy::shape()` returned
/// `Assessment::Omit` (`Comparison::NotAssessed`), while default `MirrorEffectPolicy` fails closed
/// and `Comparison::Unsupported` STILL fails closed everywhere even when `allow_replace_not_assessed = true`.
#[test]
fn replace_not_assessed_override_allows_omitted_comparison_overwrite_while_unsupported_still_fails_closed()
 {
    struct OmitPairedLeafObsPolicy;
    impl ObservationPolicy for OmitPairedLeafObsPolicy {
        type Context = ();

        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }

        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            let is_paired_leaf = matches!(
                input.source_kind,
                SourceObservation::Observed(Available::Present(Kind::File | Kind::Symlink))
            ) && matches!(
                input.target_kind,
                Available::Present(Kind::File | Kind::Symlink)
            );
            if is_paired_leaf {
                Ok(ShapeDecision::omit())
            } else {
                ObserveAll::including_one_sided().shape(ctx, input)
            }
        }
    }

    let s = Scratch::new("escape-replace-not-assessed");
    let donor = s.path("donor");
    let target_default = s.path("target_default");
    let target_opt_in = s.path("target_opt_in");
    let target_custom = s.path("target_custom");

    write_file(donor.join("item.bin"), b"fresh-donor-bytes");
    write_file(target_default.join("item.bin"), b"original-target");
    write_file(target_opt_in.join("item.bin"), b"original-target");
    write_file(target_custom.join("item.bin"), b"original-target");

    // 1. Default `MirrorEffectPolicy` (`allow_replace_not_assessed = false`) MUST fail closed on `NotAssessed`!
    let default_report = SyncStream::bind(
        OmitPairedLeafObsPolicy,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_default,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(
        default_report.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| &e.kind),
        Some(&EffectErrorKind::Unsupported)
    );
    match &default_report.lanes[0].outcome {
        LaneOutcome::Failed { primary, .. } => {
            assert_eq!(primary.stage, "prepare");
            assert_eq!(primary.relative, Path::new("item.bin"));
            assert!(
                primary.message.contains("not assessed"),
                "unexpected error: {primary}"
            );
        }
        other => {
            panic!("default MirrorEffectPolicy must fail closed on NotAssessed, got {other:?}")
        }
    }
    assert_eq!(
        fs::read(target_default.join("item.bin")).unwrap(),
        b"original-target",
        "target file must survive untouched when default MirrorEffectPolicy fails closed"
    );

    // 2. Opt-in `MirrorEffectPolicy::with_replace_not_assessed(true)` overwrites cleanly with 0 comparisons!
    let opt_in_report = SyncStream::bind(
        OmitPairedLeafObsPolicy,
        MirrorEffectPolicy::default().with_replace_not_assessed(true),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_opt_in,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(opt_in_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        opt_in_report.metrics.observation.lanes[0].comparisons_evaluated,
        0
    );
    assert_eq!(
        fs::read(target_opt_in.join("item.bin")).unwrap(),
        b"fresh-donor-bytes"
    );

    // 3. Direct custom `EffectPolicy` calling `SelectionBuilder::replace_leaf` on `NotAssessed` overwrites cleanly!
    struct DirectReplaceNotAssessed;
    impl EffectPolicy<()> for DirectReplaceNotAssessed {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let summary = builder.entry_summary(idx);
                if summary.comparison == Comparison::NotAssessed
                    && matches!(
                        summary.source_kind,
                        SourceObservation::Observed(Available::Present(Kind::File | Kind::Symlink))
                    )
                    && matches!(
                        summary.target_kind,
                        Available::Present(Kind::File | Kind::Symlink)
                    )
                {
                    builder.replace_leaf(idx, ReplaceMode::DirectReplace)?;
                } else if !summary.omitted {
                    builder.keep(idx)?;
                }
            }
            Ok(())
        }
    }
    let custom_report = SyncStream::bind(
        OmitPairedLeafObsPolicy,
        DirectReplaceNotAssessed,
        &donor,
        vec![StreamLaneSpec::writer(
            &target_custom,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(custom_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(target_custom.join("item.bin")).unwrap(),
        b"fresh-donor-bytes"
    );

    // 4. `Comparison::Unsupported` MUST STILL fail closed even when `allow_replace_not_assessed = true`
    //    AND when a custom policy calls `SelectionBuilder::replace_leaf` directly!
    struct ForceReplaceLeafPolicy;
    impl EffectPolicy<()> for ForceReplaceLeafPolicy {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                builder.replace_leaf(idx, ReplaceMode::DirectReplace)?;
            }
            Ok(())
        }
    }

    #[cfg(not(feature = "file-comparison"))]
    {
        struct ExactBytesObsPolicy;
        impl ObservationPolicy for ExactBytesObsPolicy {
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
                _input: ShapeInput<'_>,
            ) -> Result<ShapeDecision<()>, PolicyError> {
                Ok(ShapeDecision::compare(
                    ComparisonRecipe::exact_bytes(),
                    SideDemands {
                        source: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                        target: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                    },
                ))
            }
        }

        let unsup_donor = s.path("unsup_donor");
        let unsup_target = s.path("unsup_target");
        // Equal size so stat precheck passes and triggers heavy `exact_bytes` -> `Comparison::Unsupported`.
        write_file(unsup_donor.join("item.bin"), b"donor-payload-16");
        write_file(unsup_target.join("item.bin"), b"target-untouched");

        let mirror_unsup = SyncStream::bind(
            ExactBytesObsPolicy,
            MirrorEffectPolicy::default().with_replace_not_assessed(true),
            &unsup_donor,
            vec![StreamLaneSpec::writer(
                &unsup_target,
                ScopeOptions::default(),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(
            mirror_unsup.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| &e.kind),
            Some(&EffectErrorKind::Unsupported)
        );
        match &mirror_unsup.lanes[0].outcome {
            LaneOutcome::Failed { primary, .. } => {
                assert!(
                    primary.message.contains("unsupported comparison"),
                    "got: {primary}"
                );
            }
            other => panic!(
                "Unsupported comparison must fail closed even with allow_replace_not_assessed=true, got {other:?}"
            ),
        }
        assert_eq!(
            fs::read(unsup_target.join("item.bin")).unwrap(),
            b"target-untouched"
        );

        let builder_unsup = SyncStream::bind(
            ExactBytesObsPolicy,
            ForceReplaceLeafPolicy,
            &unsup_donor,
            vec![StreamLaneSpec::writer(
                &unsup_target,
                ScopeOptions::default(),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(
            builder_unsup.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| &e.kind),
            Some(&EffectErrorKind::Unsupported)
        );
        assert_eq!(
            fs::read(unsup_target.join("item.bin")).unwrap(),
            b"target-untouched"
        );
    }

    #[cfg(all(unix, feature = "file-comparison"))]
    {
        use std::os::unix::fs::MetadataExt;

        struct DirectLayoutObsPolicy;
        impl ObservationPolicy for DirectLayoutObsPolicy {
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
                _input: ShapeInput<'_>,
            ) -> Result<ShapeDecision<()>, PolicyError> {
                Ok(ShapeDecision::compare(
                    ComparisonRecipe::direct_layout(),
                    SideDemands {
                        source: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                        target: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                    },
                ))
            }
        }

        let unsup_donor = s.path("unsup_layout_donor");
        let tmp_dir = tempfile::tempdir().unwrap();
        let unsup_target = tmp_dir.path().join("unsup_layout_target");
        write_file(unsup_donor.join("item.bin"), b"donor-payload-16");
        write_file(unsup_target.join("item.bin"), b"target-untouched");

        // When `/tmp` is on a different device or tmpfs (normal on Linux), `direct_layout()`
        // yields `Comparison::Unsupported` even with `file-comparison` enabled!
        let donor_dev = fs::metadata(&unsup_donor).unwrap().dev();
        let target_dev = fs::metadata(&unsup_target).unwrap().dev();
        if donor_dev != target_dev {
            let mirror_unsup = SyncStream::bind(
                DirectLayoutObsPolicy,
                MirrorEffectPolicy::default().with_replace_not_assessed(true),
                &unsup_donor,
                vec![StreamLaneSpec::writer(
                    &unsup_target,
                    ScopeOptions::default(),
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert_eq!(
                mirror_unsup.lanes[0]
                    .primary_effect_error
                    .as_ref()
                    .map(|e| &e.kind),
                Some(&EffectErrorKind::Unsupported)
            );
            assert!(matches!(
                mirror_unsup.lanes[0].outcome,
                LaneOutcome::Failed { .. }
            ));
            assert_eq!(
                fs::read(unsup_target.join("item.bin")).unwrap(),
                b"target-untouched"
            );

            let builder_unsup = SyncStream::bind(
                DirectLayoutObsPolicy,
                ForceReplaceLeafPolicy,
                &unsup_donor,
                vec![StreamLaneSpec::writer(
                    &unsup_target,
                    ScopeOptions::default(),
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert_eq!(
                builder_unsup.lanes[0]
                    .primary_effect_error
                    .as_ref()
                    .map(|e| &e.kind),
                Some(&EffectErrorKind::Unsupported)
            );
            assert_eq!(
                fs::read(unsup_target.join("item.bin")).unwrap(),
                b"target-untouched"
            );
        }
    }
}

/// Escape Hatch 4: `SyncStream::prune_pending_children` (and `QuiescentSync::prune_pending_children`)
/// safely drops inert unentered pending child edges (`PrivateStaged` / `CreateDir` / `Expand`)
/// without creating any child directories or leaking any stages on disk, emits 0 `Step::Cleanup`
/// events, and marks root `last_coverage == Some(Coverage::Partial { .. })`.
#[test]
fn safe_prune_pending_children_skips_inert_private_siblings_without_leaking_stages_and_marks_partial_coverage()
 {
    let s = Scratch::new("escape-safe-prune-pending");
    let donor = s.path("donor");
    let target = s.path("target");

    write_file(donor.join("root.txt"), b"root-file");
    write_file(donor.join("sub_a/a.txt"), b"a");
    write_file(donor.join("sub_b/b.txt"), b"b");
    write_file(donor.join("sub_c/c.txt"), b"c");
    write_file(donor.join("expand_me/inner.txt"), b"expanded");

    fs::create_dir(&target).unwrap();
    write_file(target.join("expand_me"), b"existing-leaf-stays-untouched");

    let mut stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_create_mode(CreateMode::PrivateStaged),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Before first step (top frame unvisited): pruning returns 0.
    assert_eq!(stream.prune_pending_children(0), 0);

    // Step 1: root `""` executes `root.txt` and queues 4 inert pending child edges
    // (`sub_a`, `sub_b`, `sub_c` as `PrivateStaged`, plus `expand_me` as `Expand`).
    assert!(stream.step_once().unwrap());
    assert_no_stage_artifacts(&target);

    // Prune all 4 pending children safely before entering any of them!
    let pruned = stream.prune_pending_children(0);
    assert_eq!(
        pruned, 4,
        "expected 3 PrivateStaged dirs + 1 Expand child pruned"
    );
    assert_eq!(
        stream.prune_pending_children(0),
        0,
        "second prune must be a no-op"
    );

    let report = stream.run_to_completion().unwrap();
    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert!(
        report.lanes[0].cleanups.is_empty(),
        "safe prune must emit 0 Step::Cleanup events, got {:?}",
        report.lanes[0].cleanups
    );
    assert_eq!(report.lanes[0].accounting.staging_slots_created, 0);
    assert_eq!(
        report.lanes[0].last_coverage,
        Some(Coverage::Partial { pruned_children: 4 }),
        "pruning pending children must mark root Coverage::Partial"
    );
    assert_eq!(fs::read(target.join("root.txt")).unwrap(), b"root-file");
    assert!(!target.join("sub_a").exists());
    assert!(!target.join("sub_b").exists());
    assert!(!target.join("sub_c").exists());
    assert_eq!(
        fs::read(target.join("expand_me")).unwrap(),
        b"existing-leaf-stays-untouched"
    );
    assert_no_stage_artifacts(&target);

    // Also verify `QuiescentSync::prune_pending_children` exposes the same safe behavior!
    #[cfg(feature = "experimental-continuation")]
    {
        let q_target = s.path("q_target");
        fs::create_dir(&q_target).unwrap();
        write_file(q_target.join("expand_me"), b"q-existing-leaf");

        let mut qsync = QuiescentSync::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default().with_create_mode(CreateMode::PrivateStaged),
            &donor,
            vec![StreamLaneSpec::writer(&q_target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap();

        assert!(qsync.step_once().unwrap());
        assert_eq!(qsync.prune_pending_children(0), 4);
        let q_report = qsync.run_to_completion().unwrap();
        assert_eq!(q_report.lanes[0].outcome, LaneOutcome::Completed);
        assert!(q_report.lanes[0].cleanups.is_empty());
        assert_eq!(q_report.lanes[0].accounting.staging_slots_created, 0);
        assert_eq!(
            q_report.lanes[0].last_coverage,
            Some(Coverage::Partial { pruned_children: 4 })
        );
        assert!(!q_target.join("sub_a").exists());
        assert!(!q_target.join("sub_b").exists());
        assert!(!q_target.join("sub_c").exists());
        assert_eq!(
            fs::read(q_target.join("expand_me")).unwrap(),
            b"q-existing-leaf"
        );
        assert_no_stage_artifacts(&q_target);
    }
}

// ============================================================================
// 0.13.0 API Polish: `SelectionBuilder::preview` & Explicit `CreateMode::VisibleDirect`
// ============================================================================

/// Read-only `SelectionBuilder::preview` runs `MirrorEffectPolicy` and a JW-like
/// `Search`/`SelectedMirror` policy strictly read-only with 0 writes, 0 donor `read_link`
/// syscalls, exact `Collapse` non-descent (no double-counting), and strict `NotRequested` /
/// exhaustive-seal / `Unsupported` refusal.
#[test]
fn selection_builder_preview_read_only_mirror_jw_collapse_and_unsupported_refusal() {
    let s = Scratch::new("polish-selection-builder-preview");
    let donor = s.path("donor");
    let target = s.path("target");

    // Mixed fixture covering every `MirrorEffectPolicy` planned action.
    write_file(donor.join("same.txt"), b"equal-content");
    write_file(target.join("same.txt"), b"equal-content");
    // Sync mtime so StatKey sees `Comparison::Equal`.
    let mtime = fs::metadata(donor.join("same.txt"))
        .unwrap()
        .modified()
        .unwrap();
    fs::File::open(target.join("same.txt"))
        .unwrap()
        .set_modified(mtime)
        .unwrap();

    write_file(donor.join("changed.txt"), b"new-content-longer");
    write_file(target.join("changed.txt"), b"old");

    write_file(donor.join("fresh.txt"), b"fresh");
    #[cfg(unix)]
    std::os::unix::fs::symlink("fresh.txt", donor.join("fresh_link")).unwrap();

    write_file(donor.join("new_dir/inside.txt"), b"inside-new-dir");

    write_file(donor.join("keep_dir/sub_new.txt"), b"sub-new");
    fs::create_dir_all(target.join("keep_dir")).unwrap();

    write_file(target.join("stale.txt"), b"stale");
    write_file(target.join("stale_dir/old.txt"), b"old-sub");

    // Leaf -> directory (`Expand`)
    write_file(donor.join("expand_me/child.txt"), b"expanded");
    write_file(target.join("expand_me"), b"was-file");

    // Directory -> leaf (`Collapse`): must NOT emit a descent into `collapse_me`!
    write_file(donor.join("collapse_me"), b"now-a-file");
    write_file(
        target.join("collapse_me/nested/deep.txt"),
        b"must-not-be-descended",
    );

    // A. Drive `Walker` + `SelectionBuilder::preview` with `MirrorEffectPolicy`.
    let mirror = MirrorEffectPolicy::default();
    let mut walker = Walker::bind_roots(
        ObserveAll::including_one_sided(),
        &donor,
        vec![LaneSpec::new(&target)],
    )
    .unwrap();

    let mut visited_dirs: Vec<PathBuf> = Vec::new();
    let mut planned_by_path: Vec<(PathBuf, PlannedAction)> = Vec::new();
    let mut total_kept = 0usize;

    while let Some(step) = walker.next_step().unwrap() {
        match step {
            Step::Group(mut visit) => {
                visited_dirs.push(visit.relative().to_path_buf());
                let preview: LanePreview<()> = {
                    let lane = visit.lane_mut(0).expect("lane 0");
                    SelectionBuilder::preview(lane, &mirror).expect("mirror preview must succeed")
                };
                total_kept += preview.kept_leaves;

                let obs = visit.lane(0).expect("lane 0");
                for (slot_idx, action) in &preview.ops {
                    planned_by_path.push((obs.entry(*slot_idx).rel.to_path_buf(), *action));
                }

                // Verify `Collapse` NEVER emits a descent in `preview.descents`.
                for d in &preview.descents {
                    let rel = obs.entry(d.slot_idx).rel;
                    assert_ne!(
                        rel,
                        Path::new("collapse_me"),
                        "Collapse must not emit a descent"
                    );
                }

                let child_descents: Vec<ChildChoice<(), (), ()>> = preview
                    .descents
                    .into_iter()
                    .map(
                        |PlannedDescent {
                             slot_idx,
                             sides,
                             context,
                         }| ChildChoice {
                            name: obs.entry(slot_idx).name.to_os_string(),
                            sides,
                            context,
                            state: (),
                            acc: (),
                        },
                    )
                    .collect();
                visit.commit(CommitPlan {
                    lanes: vec![LaneCommit {
                        lane: 0,
                        child_descents,
                        extra_pruned_children: 0,
                    }],
                });
            }
            Step::Finish(_) => {}
            Step::Cleanup(_) => panic!("unexpected Cleanup during read-only preview"),
        }
    }

    // 0 writes on disk: target must remain completely untouched!
    assert!(!target.join("fresh.txt").exists());
    assert!(!target.join("fresh_link").exists());
    assert!(!target.join("new_dir").exists());
    assert_eq!(fs::read(target.join("changed.txt")).unwrap(), b"old");
    assert_eq!(fs::read(target.join("stale.txt")).unwrap(), b"stale");
    assert_eq!(fs::read(target.join("expand_me")).unwrap(), b"was-file");
    assert_eq!(
        fs::read(target.join("collapse_me/nested/deep.txt")).unwrap(),
        b"must-not-be-descended"
    );

    // 0 donor `read_link` syscalls!
    assert_eq!(
        walker.metrics().observation.donor_link_acquisitions,
        0,
        "SelectionBuilder::preview must skip execution-only donor read_link enrichment"
    );

    // Exact `Collapse` non-descent: `collapse_me` and `collapse_me/nested` were NEVER visited!
    assert!(!visited_dirs.contains(&PathBuf::from("collapse_me")));
    assert!(!visited_dirs.contains(&PathBuf::from("collapse_me/nested")));

    // Check exact planned actions across the tree.
    assert_eq!(total_kept, 1, "only same.txt should be kept");
    assert!(planned_by_path.contains(&(
        PathBuf::from("changed.txt"),
        PlannedAction::ReplaceLeaf(ReplaceMode::DirectReplace)
    )));
    assert!(planned_by_path.contains(&(PathBuf::from("fresh.txt"), PlannedAction::CreateLeaf)));
    #[cfg(unix)]
    assert!(planned_by_path.contains(&(PathBuf::from("fresh_link"), PlannedAction::CreateLeaf)));
    assert!(planned_by_path.contains(&(
        PathBuf::from("new_dir"),
        PlannedAction::CreateDir(CreateMode::Default)
    )));
    assert!(planned_by_path.contains(&(
        PathBuf::from("new_dir/inside.txt"),
        PlannedAction::CreateLeaf
    )));
    assert!(planned_by_path.contains(&(
        PathBuf::from("keep_dir"),
        PlannedAction::KeepDir {
            desired_mode: None,
            conform_xattrs: None,
        }
    )));
    assert!(planned_by_path.contains(&(
        PathBuf::from("keep_dir/sub_new.txt"),
        PlannedAction::CreateLeaf
    )));
    assert!(planned_by_path.contains(&(PathBuf::from("stale.txt"), PlannedAction::RemoveLeaf)));
    assert!(planned_by_path.contains(&(PathBuf::from("stale_dir"), PlannedAction::RemoveDir)));
    assert!(planned_by_path.contains(&(
        PathBuf::from("stale_dir/old.txt"),
        PlannedAction::RemoveLeaf
    )));
    assert!(planned_by_path.contains(&(PathBuf::from("expand_me"), PlannedAction::Expand)));
    assert!(planned_by_path.contains(&(
        PathBuf::from("expand_me/child.txt"),
        PlannedAction::CreateLeaf
    )));
    assert!(planned_by_path.contains(&(PathBuf::from("collapse_me"), PlannedAction::Collapse)));
    assert!(
        !planned_by_path
            .iter()
            .any(|(p, _)| p.starts_with("collapse_me") && p != Path::new("collapse_me")),
        "no nested ops under Collapse target dir (no double-counting!)"
    );

    // B. JW-like `Search` / `SelectedMirror` policy using `CreateIfNeeded`, `CreateDir(VisibleDirect)`,
    //    `KeepDir { desired_mode: Some(..) }`, `RenewOwned`, and `ConformMetadata`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum JwPreviewCtx {
        Search,
        SelectedMirror,
    }
    struct JwPreviewObs;
    impl ObservationPolicy for JwPreviewObs {
        type Context = JwPreviewCtx;
        fn bind_root(
            &self,
            _root: RootBinding<'_>,
        ) -> Result<RootAdmission<Self::Context>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: JwPreviewCtx::Search,
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            _ctx: &Self::Context,
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
            Ok(ShapeDecision::compare(
                ComparisonRecipe::stat_key(),
                SideDemands {
                    source: Demand {
                        attributes: true,
                        literal_link: false,
                        xattrs: None,
                    },
                    target: Demand {
                        attributes: true,
                        literal_link: false,
                        xattrs: None,
                    },
                },
            ))
        }
    }
    struct JwPreviewEffect;
    impl EffectPolicy<JwPreviewCtx> for JwPreviewEffect {
        fn select(
            &self,
            builder: &mut SelectionBuilder<'_, JwPreviewCtx>,
        ) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let s = builder.entry_summary(idx);
                let name = builder.entry(idx).name.to_os_string();
                match *builder.context() {
                    JwPreviewCtx::Search => {
                        if name == "packages" {
                            builder.create_if_needed(idx, JwPreviewCtx::Search)?;
                        } else if name == "selected" {
                            builder.create_dir(
                                idx,
                                CreateMode::VisibleDirect,
                                JwPreviewCtx::SelectedMirror,
                            )?;
                        } else if name == "existing_pkg" {
                            builder.keep_dir(idx, JwPreviewCtx::SelectedMirror, Some(0o755))?;
                        } else {
                            builder.keep(idx)?;
                        }
                    }
                    JwPreviewCtx::SelectedMirror => match (s.source_kind, s.target_kind) {
                        (
                            SourceObservation::Observed(Available::Present(Kind::File)),
                            Available::Absent,
                        ) => {
                            builder.create_leaf(idx)?;
                        }
                        (
                            SourceObservation::Observed(Available::Present(Kind::File)),
                            Available::Present(Kind::File),
                        ) if name == "renew.txt" => {
                            builder.renew_owned(
                                idx,
                                ReplaceMode::AtomicStagedReplace,
                                "cow_renew",
                            )?;
                        }
                        (
                            SourceObservation::Observed(Available::Present(Kind::File)),
                            Available::Present(Kind::File),
                        ) if name == "chmod.sh" => {
                            builder.conform_metadata(idx, true)?;
                        }
                        _ => builder.keep(idx)?,
                    },
                }
            }
            Ok(())
        }
    }

    let jw_donor = s.path("jw_donor");
    let jw_target = s.path("jw_target");
    write_file(jw_donor.join("packages/selected/art.bin"), b"artifact");
    write_file(jw_donor.join("existing_pkg/renew.txt"), b"equal-owned");
    write_file(jw_target.join("existing_pkg/renew.txt"), b"equal-owned");
    let renew_t = fs::metadata(jw_donor.join("existing_pkg/renew.txt"))
        .unwrap()
        .modified()
        .unwrap();
    fs::File::open(jw_target.join("existing_pkg/renew.txt"))
        .unwrap()
        .set_modified(renew_t)
        .unwrap();
    write_file(jw_donor.join("existing_pkg/chmod.sh"), b"#!/bin/sh\n");
    write_file(jw_target.join("existing_pkg/chmod.sh"), b"#!/bin/sh\n");

    let mut jw_walker =
        Walker::bind_roots(JwPreviewObs, &jw_donor, vec![LaneSpec::new(&jw_target)]).unwrap();
    let mut jw_ops = Vec::new();
    while let Some(step) = jw_walker.next_step().unwrap() {
        if let Step::Group(mut visit) = step {
            let preview = {
                let lane = visit.lane_mut(0).unwrap();
                SelectionBuilder::preview(lane, &JwPreviewEffect).unwrap()
            };
            let obs = visit.lane(0).unwrap();
            for (slot_idx, act) in &preview.ops {
                jw_ops.push((obs.entry(*slot_idx).rel.to_path_buf(), *act));
            }
            let child_descents = preview
                .descents
                .into_iter()
                .map(|d| ChildChoice {
                    name: obs.entry(d.slot_idx).name.to_os_string(),
                    sides: d.sides,
                    context: d.context,
                    state: (),
                    acc: (),
                })
                .collect();
            visit.commit(CommitPlan {
                lanes: vec![LaneCommit {
                    lane: 0,
                    child_descents,
                    extra_pruned_children: 0,
                }],
            });
        }
    }
    assert!(jw_ops.contains(&(
        PathBuf::from("packages"),
        PlannedAction::CreateIfNeeded { copy_xattrs: None }
    )));
    assert!(jw_ops.contains(&(
        PathBuf::from("packages/selected"),
        PlannedAction::CreateDir(CreateMode::VisibleDirect)
    )));
    assert!(jw_ops.contains(&(
        PathBuf::from("packages/selected/art.bin"),
        PlannedAction::CreateLeaf
    )));
    assert!(jw_ops.contains(&(
        PathBuf::from("existing_pkg"),
        PlannedAction::KeepDir {
            desired_mode: Some(0o755),
            conform_xattrs: None,
        }
    )));
    assert!(jw_ops.contains(&(
        PathBuf::from("existing_pkg/renew.txt"),
        PlannedAction::RenewOwned {
            mode: ReplaceMode::AtomicStagedReplace,
            reason: "cow_renew",
        }
    )));
    assert!(jw_ops.contains(&(
        PathBuf::from("existing_pkg/chmod.sh"),
        PlannedAction::ConformMetadata { executable: true }
    )));
    assert!(
        !jw_target.join("packages").exists(),
        "preview must not create any directory"
    );

    // C. Strict invariant refusals inside `SelectionBuilder::preview`:
    //    (1) Exhaustive slot coverage refusal (`seal`).
    struct IncompletePolicy;
    impl EffectPolicy<()> for IncompletePolicy {
        fn select(&self, _builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            Ok(())
        }
    }
    let mut w_inc = Walker::bind_roots(
        ObserveAll::including_one_sided(),
        &donor,
        vec![LaneSpec::new(&target)],
    )
    .unwrap();
    if let Some(Step::Group(mut visit)) = w_inc.next_step().unwrap() {
        let err = SelectionBuilder::preview(visit.lane_mut(0).unwrap(), &IncompletePolicy)
            .expect_err("incomplete selection must fail sealing in preview");
        assert_eq!(err.kind, EffectErrorKind::InvalidChoice);
        assert_eq!(err.stage, "seal");
    }

    //    (2) `NotRequested` deletion refusal on `DirectoryInput::TargetCensus`.
    struct IllegalRemoveOnNotRequested;
    impl EffectPolicy<()> for IllegalRemoveOnNotRequested {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                builder.remove_leaf(idx)?;
            }
            Ok(())
        }
    }
    struct TargetCensusObs;
    impl ObservationPolicy for TargetCensusObs {
        type Context = ();
        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::TARGET_ONLY,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            Ok(ShapeDecision::compare(
                ComparisonRecipe::stat_key(),
                SideDemands::default(),
            ))
        }
    }
    let mut w_nr = Walker::bind_roots_with_config(
        TargetCensusObs,
        &donor,
        vec![LaneSpec::new(&target)],
        WalkerConfig {
            input: DirectoryInput::TargetCensus,
            ..WalkerConfig::default()
        },
    )
    .unwrap();
    if let Some(Step::Group(mut visit)) = w_nr.next_step().unwrap() {
        let err =
            SelectionBuilder::preview(visit.lane_mut(0).unwrap(), &IllegalRemoveOnNotRequested)
                .expect_err("remove_leaf on NotRequested source must be refused in preview");
        assert_eq!(err.kind, EffectErrorKind::InvalidChoice);
    }

    //    (3) Strict `Comparison::Unsupported` / `NotAssessed` refusal in `SelectionBuilder::preview`.
    struct OmitCompareObs;
    impl ObservationPolicy for OmitCompareObs {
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
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            Ok(ShapeDecision::omit())
        }
    }
    let na_donor = s.path("na_donor");
    let na_target = s.path("na_target");
    write_file(na_donor.join("a.bin"), b"donor-payload-16");
    write_file(na_target.join("a.bin"), b"target-untouched");
    let mut w_na =
        Walker::bind_roots(OmitCompareObs, &na_donor, vec![LaneSpec::new(&na_target)]).unwrap();
    if let Some(Step::Group(mut visit)) = w_na.next_step().unwrap() {
        let err =
            SelectionBuilder::preview(visit.lane_mut(0).unwrap(), &MirrorEffectPolicy::default())
                .expect_err(
                    "default MirrorEffectPolicy must fail closed on NotAssessed in preview",
                );
        assert_eq!(err.kind, EffectErrorKind::Unsupported);
    }

    // Also test `Comparison::Unsupported` (cross-device `direct_layout()` on Unix or `exact_bytes()` without `file-comparison`).
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        struct DirectLayoutObs;
        impl ObservationPolicy for DirectLayoutObs {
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
                _input: ShapeInput<'_>,
            ) -> Result<ShapeDecision<()>, PolicyError> {
                Ok(ShapeDecision::compare(
                    ComparisonRecipe::direct_layout(),
                    SideDemands {
                        source: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                        target: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                    },
                ))
            }
        }
        let tmp_dir = tempfile::tempdir().unwrap();
        let cross_target = tmp_dir.path().join("cross_target");
        write_file(cross_target.join("a.bin"), b"target-untouched");
        if fs::metadata(&na_donor).unwrap().dev() != fs::metadata(&cross_target).unwrap().dev() {
            let mut w_unsup = Walker::bind_roots(
                DirectLayoutObs,
                &na_donor,
                vec![LaneSpec::new(&cross_target)],
            )
            .unwrap();
            if let Some(Step::Group(mut visit)) = w_unsup.next_step().unwrap() {
                let err = SelectionBuilder::preview(
                    visit.lane_mut(0).unwrap(),
                    &MirrorEffectPolicy::default().with_replace_not_assessed(true),
                )
                .expect_err("Comparison::Unsupported must always fail closed in preview");
                assert_eq!(err.kind, EffectErrorKind::Unsupported);
            }
        }
    }
}

/// Explicit `CreateMode::VisibleDirect` MUST always stay `VisibleDirect` (0 private stages /
/// 0 `renameat2`) even when `ScopeOptions::publication` is `PreferPrivate` or `RequirePrivate`,
/// while `MirrorEffectPolicy::default()` (`CreateMode::Default`) continues to honor
/// `ScopeOptions::publication` on both absent roots and interior `CreateDir` subtrees.
#[cfg(unix)]
#[test]
fn explicit_visible_direct_overrides_scope_prefer_private_and_require_private() {
    struct ExplicitVisibleDirPolicy;
    impl EffectPolicy<()> for ExplicitVisibleDirPolicy {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let s = builder.entry_summary(idx);
                match (s.source_kind, s.target_kind) {
                    (
                        SourceObservation::Observed(Available::Present(Kind::Directory)),
                        Available::Absent,
                    ) => {
                        builder.create_dir(idx, CreateMode::VisibleDirect, ())?;
                    }
                    (
                        SourceObservation::Observed(Available::Present(Kind::File)),
                        Available::Absent,
                    ) => {
                        builder.create_leaf(idx)?;
                    }
                    _ => builder.keep(idx)?,
                }
            }
            Ok(())
        }
    }

    let s = Scratch::new("polish-explicit-visible-direct");
    let donor = s.path("donor");
    write_file(donor.join("sub/nested/leaf.txt"), b"visible-payload");

    // 1. Existing Tier 1 (`0700`) and Tier 2 (`0755`) target roots with `PreferPrivate` and `RequirePrivate`:
    //    explicit `builder.create_dir(slot, CreateMode::VisibleDirect, ())` creates visibly with 0 staging slots!
    for (tag, parent_mode, scope_pub) in [
        ("tier2_prefer", 0o755u32, PublicationPolicy::PreferPrivate),
        ("tier1_prefer", 0o700u32, PublicationPolicy::PreferPrivate),
        ("tier2_require", 0o755u32, PublicationPolicy::RequirePrivate),
    ] {
        let target = s.path(&format!("tgt_explicit_{tag}"));
        fs::create_dir(&target).unwrap();
        set_mode(&target, parent_mode);

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            ExplicitVisibleDirPolicy,
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkOrCopy,
                    publication: scope_pub,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            report.lanes[0].accounting.staging_slots_created, 0,
            "explicit CreateMode::VisibleDirect must create visibly with 0 private stages ({tag})"
        );
        assert_eq!(
            fs::read(target.join("sub/nested/leaf.txt")).unwrap(),
            b"visible-payload"
        );
        assert_no_stage_artifacts(&target);
    }

    // 2. `MirrorEffectPolicy::default().with_create_mode(CreateMode::VisibleDirect)` also stays visible!
    let target_mirror_vis = s.path("tgt_mirror_explicit_vis");
    fs::create_dir(&target_mirror_vis).unwrap();
    set_mode(&target_mirror_vis, 0o755);
    let mirror_vis_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_create_mode(CreateMode::VisibleDirect),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_mirror_vis,
            ScopeOptions {
                copy_policy: CopyPolicy::ReflinkOrCopy,
                publication: PublicationPolicy::PreferPrivate,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(mirror_vis_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        mirror_vis_report.lanes[0].accounting.staging_slots_created,
        0
    );
    assert_eq!(
        fs::read(target_mirror_vis.join("sub/nested/leaf.txt")).unwrap(),
        b"visible-payload"
    );

    // 3. Default `MirrorEffectPolicy::default()` (`CreateMode::Default`) STILL honors
    //    `ScopeOptions::publication = PreferPrivate` on both existing roots and absent roots!
    let target_mirror_def = s.path("tgt_mirror_default_prefer");
    fs::create_dir(&target_mirror_def).unwrap();
    set_mode(&target_mirror_def, 0o755);
    let mirror_def_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_mirror_def,
            ScopeOptions {
                copy_policy: CopyPolicy::ReflinkOrCopy,
                publication: PublicationPolicy::PreferPrivate,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(mirror_def_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        mirror_def_report.lanes[0].accounting.staging_slots_created, 1,
        "MirrorEffectPolicy::default() (CreateMode::Default) must honor ScopeOptions::publication = PreferPrivate"
    );
    assert_eq!(
        fs::read(target_mirror_def.join("sub/nested/leaf.txt")).unwrap(),
        b"visible-payload"
    );
    assert_no_stage_artifacts(&target_mirror_def);

    // 4. Absent root (`WriteOperation::CreateOnly`) with `ScopeOptions::publication = PreferPrivate`
    //    and `MirrorEffectPolicy::default()` creates 1 root private stage.
    let absent_parent = s.path("absent_parent_0755");
    fs::create_dir(&absent_parent).unwrap();
    set_mode(&absent_parent, 0o755);
    let absent_root = absent_parent.join("new_root");
    let absent_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::create_only(
            &absent_root,
            ScopeOptions {
                copy_policy: CopyPolicy::ReflinkOrCopy,
                publication: PublicationPolicy::PreferPrivate,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(absent_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(absent_report.lanes[0].accounting.staging_slots_created, 1);
    assert_eq!(
        fs::read(absent_root.join("sub/nested/leaf.txt")).unwrap(),
        b"visible-payload"
    );
    assert_no_stage_artifacts(&absent_parent);
}

// ============================================================================
// Wave 3b: Focused Traversal (`DeclaredDirectory::{Focused, PhysicalShallow,
// PhysicalSubtree}`) and `DeclaredRole::RouteOnly` Routing Guards
// ============================================================================

/// Wave 3b Witness 1: Astra's 2-receiver focused-traversal counterexample.
///
/// S, A, and B start agreeing on `docs/a` and `cache/base`. S changes `docs/a` (and adds
/// `docs/new.txt`); B independently acquires `cache/local` outside the focus.
/// A focused walk (`"" -> Focused([route_only("docs")])`, `"docs" -> PhysicalSubtree`):
/// - refreshes `docs/` on BOTH A and B with only 1 donor readdir and 2 target readdirs,
/// - leaves B's `cache/local` completely untouched (never listed or deleted),
/// - reports `Coverage::Partial { pruned_children: 0 }` at root (never falsely claiming whole-tree `Complete`).
#[test]
fn wave3_astra_two_receiver_focused_traversal_refreshes_docs_preserves_b_cache_and_marks_partial_coverage()
 {
    use diff_dirs_tree_inspect::observation::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    let s = Scratch::new("w3-astra-focused-2rx");
    let donor = s.path("s");
    let target_a = s.path("a");
    let target_b = s.path("b");

    // Initial agreement across S, A, B.
    for root in [&donor, &target_a, &target_b] {
        write_file(root.join("docs/a"), b"v1-docs");
        write_file(root.join("cache/base"), b"base-cache");
    }
    // S updates `docs/a` and adds `docs/new.txt`.
    write_file(donor.join("docs/a"), b"v2-updated-docs");
    write_file(donor.join("docs/new.txt"), b"fresh-doc");
    // B independently acquires `cache/local` outside the focus.
    write_file(target_b.join("cache/local"), b"b-only-unfocused-cache");

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("docs", true, true)]),
    );
    manifest.insert(PathBuf::from("docs"), DeclaredDirectory::PhysicalSubtree);

    let cfg = SyncStreamConfig {
        walker: WalkerConfig {
            input: DirectoryInput::manifest(manifest),
            ..WalkerConfig::default()
        },
        ..SyncStreamConfig::default()
    };

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
            StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
        ],
        cfg,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(report.lanes.len(), 2);
    for lane in &report.lanes {
        assert_eq!(lane.outcome, LaneOutcome::Completed);
        assert_eq!(
            lane.last_coverage,
            Some(Coverage::Partial { pruned_children: 0 }),
            "focused root MUST report Partial coverage, never falsely claiming whole-tree Complete"
        );
    }

    // Both A and B refreshed `docs/`.
    for root in [&target_a, &target_b] {
        assert_eq!(fs::read(root.join("docs/a")).unwrap(), b"v2-updated-docs");
        assert_eq!(fs::read(root.join("docs/new.txt")).unwrap(), b"fresh-doc");
    }
    // B's `cache/local` outside the focus stayed completely untouched.
    assert_eq!(
        fs::read(target_b.join("cache/local")).unwrap(),
        b"b-only-unfocused-cache"
    );
    assert_eq!(
        fs::read(target_b.join("cache/base")).unwrap(),
        b"base-cache"
    );

    // Exact physical readdir count: 0 at root, 1 on donor `docs/`, 2 on targets `docs/`.
    assert_eq!(report.metrics.observation.donor_listings, 1);
    assert_eq!(report.metrics.observation.target_listings, 2);
}

/// Wave 3b Witness 2: `RouteOnly` prefix blocked by a file at `packages` refuses cleanly without
/// deleting or expanding `packages`; and `RouteOnly` prefix with absent `packages` and a clean/no-op
/// deeper endpoint creates 0 target directories (while a real deeper write lazily creates it).
#[test]
fn wave3_route_only_prefix_refuses_blocking_leaf_and_avoids_empty_dir_creation_on_noop() {
    use diff_dirs_tree_inspect::observation::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    let s = Scratch::new("w3-route-only-guards");
    let donor = s.path("donor");
    write_file(donor.join("packages/app/index.js"), b"console.log('ok');");

    // 1. Target has a blocking regular file at `packages`: MUST refuse with EffectErrorKind::Refused
    //    without deleting or expanding `packages`!
    let target_blocked = s.path("target_blocked");
    fs::create_dir_all(&target_blocked).unwrap();
    write_file(
        target_blocked.join("packages"),
        b"blocking-file-must-survive",
    );

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("packages", true, true)]),
    );
    manifest.insert(
        PathBuf::from("packages"),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("app", true, true)]),
    );
    manifest.insert(
        PathBuf::from("packages/app"),
        DeclaredDirectory::PhysicalSubtree,
    );

    let blocked_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_blocked,
            ScopeOptions::default(),
        )],
        SyncStreamConfig {
            walker: WalkerConfig {
                input: DirectoryInput::manifest(manifest.clone()),
                ..WalkerConfig::default()
            },
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(
        matches!(blocked_report.lanes[0].outcome, LaneOutcome::Failed { .. }),
        "blocking file at RouteOnly prefix must fail lane closed"
    );
    assert_eq!(
        blocked_report.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| &e.kind),
        Some(&EffectErrorKind::Refused),
        "blocking file at RouteOnly prefix must emit EffectErrorKind::Refused"
    );
    assert_eq!(
        fs::read(target_blocked.join("packages")).unwrap(),
        b"blocking-file-must-survive",
        "blocking file at RouteOnly prefix must remain untouched"
    );
    assert_eq!(blocked_report.lanes[0].accounting.progress.files_removed, 0);
    assert_eq!(
        blocked_report.lanes[0]
            .accounting
            .progress
            .directories_created,
        0
    );

    // 2. Absent `packages` with clean/no-op deeper endpoint (e.g. non-existent focused leaf):
    //    MUST create 0 target directories!
    let target_noop = s.path("target_noop");
    fs::create_dir_all(&target_noop).unwrap();

    let mut noop_manifest = BTreeMap::new();
    noop_manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("packages", true, true)]),
    );
    noop_manifest.insert(
        PathBuf::from("packages"),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("app", true, true)]),
    );
    noop_manifest.insert(
        PathBuf::from("packages/app"),
        DeclaredDirectory::Exact(vec![DeclaredEntry {
            name: "does-not-exist.txt".into(),
            source_requested: true,
            target_requested: true,
        }]),
    );

    let noop_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_noop,
            ScopeOptions::default(),
        )],
        SyncStreamConfig {
            walker: WalkerConfig {
                input: DirectoryInput::manifest(noop_manifest),
                ..WalkerConfig::default()
            },
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(noop_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        noop_report.lanes[0].accounting.progress.directories_created, 0,
        "RouteOnly prefix with zero deeper writes MUST create 0 target directories"
    );
    assert!(
        !target_noop.join("packages").exists(),
        "empty RouteOnly prefix directory must NOT be materialized on no-op"
    );
    assert_eq!(noop_report.metrics.observation.donor_listings, 0);
    assert_eq!(noop_report.metrics.observation.target_listings, 0);

    // 3. Absent `packages` with an actual deeper write lazily materializes `packages/app` and writes `index.js`.
    let target_write = s.path("target_write");
    fs::create_dir_all(&target_write).unwrap();
    let write_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_write,
            ScopeOptions::default(),
        )],
        SyncStreamConfig {
            walker: WalkerConfig {
                input: DirectoryInput::manifest(manifest),
                ..WalkerConfig::default()
            },
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(write_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(target_write.join("packages/app/index.js")).unwrap(),
        b"console.log('ok');"
    );
}

/// Wave 3b Witness 3: `SelectionBuilder` directly rejects all forbidden mutations on `RouteOnly`
/// slots (`remove_leaf`, `remove_dir`, `replace_leaf`, `renew_owned`, `conform_metadata`,
/// `conform_xattrs`, `create_leaf`, `expand`, `collapse`, unconditional `create_dir`, managed
/// `keep_dir`, and managed `create_if_needed`) with `EffectErrorKind::InvalidChoice`, while
/// allowing `keep`, paired `traverse_dir`, and `create_route_if_needed`.
#[test]
fn wave3_selection_builder_enforces_route_only_guards_directly() {
    use diff_dirs_tree_inspect::observation::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    struct ProbeRouteOnlyPolicy;

    impl EffectPolicy<()> for ProbeRouteOnlyPolicy {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let name = builder.entry(idx).name.to_os_string();
                let s = builder.entry_summary(idx);
                assert_eq!(
                    s.declared_role,
                    Some(diff_dirs_tree_inspect::DeclaredRole::RouteOnly),
                    "expected RouteOnly on {name:?}"
                );

                // Every forbidden mutating / managed method MUST fail with InvalidChoice!
                assert_eq!(
                    builder.create_leaf(idx).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder
                        .replace_leaf(idx, ReplaceMode::DirectReplace)
                        .unwrap_err()
                        .kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder
                        .renew_owned(idx, ReplaceMode::DirectReplace, "probe")
                        .unwrap_err()
                        .kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder.conform_metadata(idx, true).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder
                        .conform_xattrs(idx, diff_dirs_transfer_sync::XattrNamespace::UserOnly)
                        .unwrap_err()
                        .kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder.remove_leaf(idx).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder.remove_dir(idx, ()).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder
                        .create_dir(idx, CreateMode::VisibleDirect, ())
                        .unwrap_err()
                        .kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder.expand(idx, ()).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder.collapse(idx, ()).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder.keep_dir(idx, (), None).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder.keep_dir(idx, (), Some(0o755)).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );
                assert_eq!(
                    builder.create_if_needed(idx, ()).unwrap_err().kind,
                    EffectErrorKind::InvalidChoice
                );

                if name == OsStr::new("paired") {
                    builder.traverse_dir(idx, ())?;
                } else if name == OsStr::new("absent_tgt") {
                    // Unpaired traverse_dir forbidden; create_route_if_needed allowed!
                    assert_eq!(
                        builder.traverse_dir(idx, ()).unwrap_err().kind,
                        EffectErrorKind::InvalidChoice
                    );
                    builder.create_route_if_needed(idx, ())?;
                } else {
                    // Target-only directory cannot use traverse_dir on RouteOnly; keep is allowed!
                    assert_eq!(
                        builder.traverse_dir(idx, ()).unwrap_err().kind,
                        EffectErrorKind::InvalidChoice
                    );
                    builder.keep(idx)?;
                }
            }
            Ok(())
        }
    }

    let s = Scratch::new("w3-selection-builder-route-only");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir_all(donor.join("paired")).unwrap();
    fs::create_dir_all(donor.join("absent_tgt")).unwrap();
    fs::create_dir_all(target.join("paired")).unwrap();
    fs::create_dir_all(target.join("target_only")).unwrap();

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![
            FocusedEntry::route_only("paired", true, true),
            FocusedEntry::route_only("absent_tgt", true, true),
            FocusedEntry::route_only("target_only", true, true),
        ]),
    );

    let mut walker: Walker<ObserveAll, (), ()> = Walker::bind_roots_with_config(
        ObserveAll::including_one_sided(),
        &donor,
        vec![LaneSpec::new(&target)],
        WalkerConfig {
            input: DirectoryInput::manifest(manifest),
            ..WalkerConfig::default()
        },
    )
    .unwrap();

    let mut previewed_root = false;
    while let Some(step) = walker.next_step().unwrap() {
        if let Step::Group(mut visit) = step {
            if visit.relative() == Path::new("") {
                let enrichable = visit.lane_mut(0).unwrap();
                let preview = SelectionBuilder::preview(enrichable, &ProbeRouteOnlyPolicy).unwrap();
                assert_eq!(preview.kept_leaves, 1, "target_only kept");
                assert_eq!(
                    preview.ops.len(),
                    2,
                    "paired traverse_dir + absent_tgt create_route_if_needed"
                );
                assert!(
                    preview
                        .ops
                        .iter()
                        .any(|(_, a)| matches!(a, PlannedAction::TraverseDir))
                );
                assert!(
                    preview
                        .ops
                        .iter()
                        .any(|(_, a)| matches!(a, PlannedAction::CreateRouteIfNeeded))
                );
                previewed_root = true;
            }
            visit.commit_default();
        }
    }
    assert!(previewed_root);
}

// ============================================================================
// Wave 4: Truthful Internal Publication Receipts (3 Mandatory Astra Sequences)
// ============================================================================

/// Wave 4 Counterexample 1: Child finishes inside a private root, then sibling fails ->
/// child work succeeded locally (`local_completed > 0`, `unpublished_aborted == local_completed`),
/// `visible_completed == 0`, `published_roots == 0`, nothing published on disk.
#[cfg(unix)]
#[test]
fn wave4_receipt_child_finishes_inside_private_root_then_sibling_fails_nothing_published() {
    let s = Scratch::new("w4-receipt-private-sibling-fail");
    use diff_dirs_transfer_sync::Progress;
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("pkg/a/good1.txt"), b"good-1");
    write_file(donor.join("pkg/a/good2.txt"), b"good-2");
    write_file(donor.join("pkg/b/bad.txt"), b"boom");
    fs::create_dir(&target).unwrap();
    set_mode(&target, 0o755);

    let faults = StreamFaults::new();
    faults.inject_write_error("pkg/b/bad.txt", "sibling b failed inside private stage");

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_publication_policy(PublicationPolicy::RequirePrivate),
        &donor,
        vec![StreamLaneSpec::writer(
            &target,
            ScopeOptions {
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let lane = &report.lanes[0];
    match &lane.outcome {
        LaneOutcome::Failed {
            visible_completed, ..
        } => {
            assert_eq!(
                *visible_completed, 0,
                "unpublished private stage must report 0 visible_completed"
            );
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(
        lane.primary_effect_error.as_ref().map(|e| &e.kind),
        Some(&EffectErrorKind::InjectedFault)
    );
    // Local work completed inside stage before sibling failed: `pkg` + `pkg/a` + `good1` + `good2` + `pkg/b` = 5.
    assert_eq!(lane.accounting.local_completed, 5);
    assert_eq!(lane.accounting.unpublished_aborted, 5);
    assert_eq!(lane.accounting.provisional_completed, 0);
    assert_eq!(lane.accounting.visible_completed, 0);
    assert_eq!(lane.accounting.published_roots, 0);
    assert_eq!(lane.accounting.progress, Progress::default());
    assert_eq!(lane.accounting.staging_slots_created, 1);
    assert_eq!(lane.accounting.planned, 6); // pkg, a, good1, good2, b, bad
    assert!(!lane.accounting.policy.satisfied);
    assert_eq!(
        lane.accounting.local_completed,
        lane.accounting.visible_completed
            + lane.accounting.provisional_completed
            + lane.accounting.unpublished_aborted
    );
    assert!(!target.join("pkg").exists());
    assert_no_stage_artifacts(&target);

    // Also verify the same conservation invariant on an unpublished `ExpandStage`!
    let target_exp = s.path("target_expand");
    write_file(target_exp.join("pkg"), b"old-leaf-intact");
    let faults_exp = StreamFaults::new();
    faults_exp.inject_write_error("pkg/b/bad.txt", "sibling b failed inside expand stage");
    let exp_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_exp,
            ScopeOptions {
                faults: faults_exp,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let exp_lane = &exp_report.lanes[0];
    assert!(matches!(
        exp_lane.outcome,
        LaneOutcome::Failed {
            visible_completed: 0,
            ..
        }
    ));
    assert_eq!(exp_lane.accounting.local_completed, 4); // a, good1, good2, b (root expand dir created on stage open)
    assert_eq!(exp_lane.accounting.unpublished_aborted, 4);
    assert_eq!(exp_lane.accounting.provisional_completed, 0);
    assert_eq!(exp_lane.accounting.visible_completed, 0);
    assert_eq!(exp_lane.accounting.published_roots, 0);
    assert_eq!(exp_lane.accounting.progress, Progress::default());
    assert_eq!(
        fs::read(target_exp.join("pkg")).unwrap(),
        b"old-leaf-intact"
    );
    assert_no_stage_artifacts(&target_exp);
}

/// Wave 4 Counterexample 2: Root `atomic_noreplace_rename` succeeds, then wrapper `rmdir` fails ->
/// receipt MUST still report the root as published (`published_roots == 1`, `visible_completed`
/// and `progress` reflect the full published subtree) while lane outcome is `Failed` preserving
/// the wrapper cleanup cause! Tested for BOTH a child private root and an absent target root.
#[cfg(unix)]
#[test]
fn wave4_receipt_root_rename_succeeds_then_wrapper_rmdir_fails_preserves_published_credit() {
    let s = Scratch::new("w4-receipt-wrapper-fail");
    let donor = s.path("donor");
    write_file(donor.join("payload/a.txt"), b"alpha");
    write_file(donor.join("payload/ro_sub/secret.txt"), b"beta");
    set_mode(donor.join("payload/ro_sub"), 0o550);
    set_mode(donor.join("payload"), 0o755);

    // 1. Child private root (`payload`) published into existing `0755` target, wrapper rmdir fails.
    let target_child = s.path("target_child");
    fs::create_dir(&target_child).unwrap();
    set_mode(&target_child, 0o755);
    let faults1 = StreamFaults::new();
    faults1.inject_wrapper_cleanup_error("payload", "wrapper rmdir failed after publish");

    let r1 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_publication_policy(PublicationPolicy::RequirePrivate),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_child,
            ScopeOptions {
                faults: faults1,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let l1 = &r1.lanes[0];
    match &l1.outcome {
        LaneOutcome::Failed {
            primary,
            visible_completed,
            ..
        } => {
            assert_eq!(primary.stage, "remove_private_wrapper");
            assert!(
                primary
                    .message
                    .contains("wrapper rmdir failed after publish")
            );
            assert_eq!(*visible_completed, 4);
        }
        other => panic!("expected Failed on wrapper rmdir error, got {other:?}"),
    }
    assert_eq!(
        l1.primary_effect_error.as_ref().map(|e| e.stage),
        Some("remove_private_wrapper")
    );
    assert_eq!(l1.accounting.published_roots, 1);
    assert_eq!(l1.accounting.visible_completed, 4);
    assert_eq!(l1.accounting.local_completed, 4);
    assert_eq!(l1.accounting.provisional_completed, 0);
    assert_eq!(l1.accounting.unpublished_aborted, 0);
    assert_eq!(l1.accounting.progress.directories_created, 2);
    assert_eq!(l1.accounting.progress.files_copied, 2);
    assert!(!l1.accounting.policy.satisfied);
    assert_eq!(
        fs::read(target_child.join("payload/a.txt")).unwrap(),
        b"alpha"
    );
    assert_eq!(
        fs::read(target_child.join("payload/ro_sub/secret.txt")).unwrap(),
        b"beta"
    );
    set_mode(target_child.join("payload/ro_sub"), 0o755);
    assert_no_stage_artifacts(&target_child);

    // 2. Absent target root (`CreateOnly` with `RequirePrivate` Tier 2 wrapper), wrapper rmdir fails.
    let donor_root = s.path("donor_root");
    write_file(donor_root.join("a.txt"), b"root-alpha");
    write_file(donor_root.join("sub/b.txt"), b"root-beta");
    let parent_root = s.path("absent_root_parent");
    fs::create_dir(&parent_root).unwrap();
    set_mode(&parent_root, 0o755);
    let absent_target = parent_root.join("new_root");
    let faults2 = StreamFaults::new();
    faults2.inject_wrapper_cleanup_error("", "root wrapper rmdir failed after publish");

    let r2 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor_root,
        vec![StreamLaneSpec::create_only(
            &absent_target,
            ScopeOptions {
                publication: PublicationPolicy::RequirePrivate,
                faults: faults2,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let l2 = &r2.lanes[0];
    match &l2.outcome {
        LaneOutcome::Failed {
            primary,
            visible_completed,
            ..
        } => {
            assert_eq!(primary.stage, "remove_private_wrapper");
            assert_eq!(*visible_completed, 4); // root + a.txt + sub + b.txt
        }
        other => panic!("expected Failed on root wrapper rmdir error, got {other:?}"),
    }
    assert_eq!(l2.accounting.published_roots, 1);
    assert_eq!(l2.accounting.visible_completed, 4);
    assert_eq!(l2.accounting.local_completed, 4);
    assert_eq!(l2.accounting.provisional_completed, 0);
    assert_eq!(l2.accounting.unpublished_aborted, 0);
    assert_eq!(l2.accounting.progress.directories_created, 2);
    assert_eq!(l2.accounting.progress.files_copied, 2);
    assert!(!l2.accounting.policy.satisfied);
    assert_eq!(
        fs::read(absent_target.join("a.txt")).unwrap(),
        b"root-alpha"
    );
    assert_eq!(
        fs::read(absent_target.join("sub/b.txt")).unwrap(),
        b"root-beta"
    );
    assert_no_stage_artifacts(&parent_root);

    set_mode(donor.join("payload/ro_sub"), 0o755);
}

/// Wave 4 Counterexample 3: Two selected roots (`packages/a/cache`, `packages/b/cache`) trigger
/// one shared lazy `packages/` `CreateIfNeeded` ancestor -> **exactly 1** shared routing creation
/// counted at `packages/`, independent of child traversal order and never double-counted (and
/// still counted once even if the second child fails inside a private stage!).
#[test]
fn wave4_receipt_two_selected_roots_share_one_lazy_packages_ancestor_order_independent() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Ctx {
        Search,
        Selected,
    }

    struct LazyPackagesObs;
    impl ObservationPolicy for LazyPackagesObs {
        type Context = Ctx;

        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<Ctx>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: Ctx::Search,
                sides: Sides {
                    source: root.source_kind == Some(Kind::Directory),
                    target: root.target_kind == Some(Kind::Directory),
                },
            })
        }

        fn shape(
            &self,
            ctx: &Ctx,
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<Ctx>, PolicyError> {
            let src_dir = matches!(
                input.source_kind,
                SourceObservation::Observed(Available::Present(Kind::Directory))
            );
            let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
            let mut d =
                ShapeDecision::compare(ComparisonRecipe::stat_key(), SideDemands::default());
            if src_dir {
                let next = if *ctx == Ctx::Selected || input.name == "cache" {
                    Ctx::Selected
                } else {
                    Ctx::Search
                };
                d = d.with_descent(
                    Sides {
                        source: true,
                        target: tgt_dir,
                    },
                    next,
                );
            }
            Ok(d)
        }
    }

    struct LazyPackagesEffect {
        cache_mode: CreateMode,
    }
    impl EffectPolicy<Ctx> for LazyPackagesEffect {
        fn select(&self, builder: &mut SelectionBuilder<'_, Ctx>) -> Result<(), EffectError> {
            let ctx = *builder.context();
            for idx in 0..builder.len() {
                let s = builder.entry_summary(idx);
                let name = builder.entry(idx).name.to_os_string();
                match ctx {
                    Ctx::Search => match (s.source_kind, s.target_kind) {
                        (
                            SourceObservation::Observed(Available::Present(Kind::Directory)),
                            Available::Absent,
                        ) => {
                            if name == OsStr::new("cache") {
                                builder.create_dir(idx, self.cache_mode, Ctx::Selected)?;
                            } else {
                                builder.create_if_needed(idx, Ctx::Search)?;
                            }
                        }
                        (
                            SourceObservation::Observed(Available::Present(Kind::Directory)),
                            Available::Present(Kind::Directory),
                        ) => {
                            builder.keep_dir(idx, Ctx::Search, None)?;
                        }
                        _ => builder.keep(idx)?,
                    },
                    Ctx::Selected => match (s.source_kind, s.target_kind) {
                        (
                            SourceObservation::Observed(Available::Present(Kind::File)),
                            Available::Absent,
                        ) => {
                            builder.create_leaf(idx)?;
                        }
                        (
                            SourceObservation::Observed(Available::Present(Kind::Directory)),
                            Available::Absent,
                        ) => {
                            builder.create_dir(idx, CreateMode::VisibleDirect, Ctx::Selected)?;
                        }
                        _ => builder.keep(idx)?,
                    },
                }
            }
            Ok(())
        }
    }

    let s = Scratch::new("w4-receipt-lazy-shared");

    // Run in BOTH child traversal orders:
    // Order 1: `a` (visited first) + `b` (visited second) + `c_noop` (unselected leaf, never materialized)
    // Order 2: `z_a` (visited second) + `a_b` (visited first) + `c_noop`
    let mut reports = Vec::new();
    for (tag, first_child, second_child) in [("order_ab", "a", "b"), ("order_ba", "z_a", "a_b")] {
        let donor = s.path(&format!("donor_{tag}"));
        let target = s.path(&format!("target_{tag}"));
        write_file(
            donor.join(format!("packages/{first_child}/cache/one.txt")),
            b"one",
        );
        write_file(
            donor.join(format!("packages/{second_child}/cache/two.txt")),
            b"two",
        );
        write_file(donor.join("packages/c_noop/ignored.txt"), b"not-selected");
        fs::create_dir(&target).unwrap();

        let report = SyncStream::bind(
            LazyPackagesObs,
            LazyPackagesEffect {
                cache_mode: CreateMode::VisibleDirect,
            },
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "{tag}");
        // `packages` MUST appear EXACTLY ONCE on its own owning coordinate!
        assert_eq!(
            lane.materialized_lazy_ancestors
                .iter()
                .filter(|p| p.as_path() == Path::new("packages"))
                .count(),
            1,
            "{tag}: packages/ must be counted exactly once, got {:?}",
            lane.materialized_lazy_ancestors
        );
        // `packages` is finalized AFTER both child subtrees (owning coordinate in postorder).
        assert_eq!(
            lane.materialized_lazy_ancestors.last(),
            Some(&PathBuf::from("packages"))
        );
        // Exact 3 lazy ancestors materialized (`packages`, `packages/<first>`, `packages/<second>`);
        // `packages/c_noop` was NEVER materialized!
        assert_eq!(lane.materialized_lazy_ancestors.len(), 3);
        assert_eq!(lane.accounting.lazy_ancestors_materialized, 3);
        assert!(!target.join("packages/c_noop").exists());
        // Exact 5 directories created: `packages`, `first`, `first/cache`, `second`, `second/cache`
        // (NEVER 6!) + 2 files = 7 planned and 7 visible_completed!
        assert_eq!(lane.accounting.progress.directories_created, 5);
        assert_eq!(lane.accounting.progress.files_copied, 2);
        assert_eq!(lane.accounting.planned, 7);
        assert_eq!(lane.accounting.visible_completed, 7);
        assert_eq!(lane.accounting.local_completed, 7);
        assert_eq!(lane.accounting.provisional_completed, 0);
        assert_eq!(lane.accounting.unpublished_aborted, 0);
        assert_eq!(
            fs::read(target.join(format!("packages/{first_child}/cache/one.txt"))).unwrap(),
            b"one"
        );
        assert_eq!(
            fs::read(target.join(format!("packages/{second_child}/cache/two.txt"))).unwrap(),
            b"two"
        );
        reports.push(lane.accounting.clone());
    }

    // Both traversal orders MUST produce identical accounting!
    assert_eq!(
        reports[0], reports[1],
        "shared lazy ancestor accounting must be completely independent of child traversal order"
    );

    // Also test failure in the second child's private stage AFTER `packages/` was materialized:
    // `packages/` must STILL be credited exactly once on `packages/` during `Step::Cleanup`!
    #[cfg(unix)]
    {
        let donor_fail = s.path("donor_lazy_fail");
        let target_fail = s.path("target_lazy_fail");
        write_file(donor_fail.join("packages/a/cache/one.txt"), b"one");
        write_file(donor_fail.join("packages/b/cache/bad.txt"), b"boom");
        set_mode(donor_fail.join("packages"), 0o755);
        set_mode(donor_fail.join("packages/a"), 0o755);
        set_mode(donor_fail.join("packages/b"), 0o755);
        set_mode(donor_fail.join("packages/a/cache"), 0o755);
        set_mode(donor_fail.join("packages/b/cache"), 0o755);
        fs::create_dir(&target_fail).unwrap();
        set_mode(&target_fail, 0o755);

        let faults = StreamFaults::new();
        faults.inject_write_error(
            "packages/b/cache/bad.txt",
            "second root failed in private stage",
        );

        let report = SyncStream::bind(
            LazyPackagesObs,
            LazyPackagesEffect {
                cache_mode: CreateMode::RequirePrivate,
            },
            &donor_fail,
            vec![StreamLaneSpec::writer(
                &target_fail,
                ScopeOptions {
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        assert!(matches!(lane.outcome, LaneOutcome::Failed { .. }));
        assert_eq!(
            lane.materialized_lazy_ancestors
                .iter()
                .filter(|p| p.as_path() == Path::new("packages"))
                .count(),
            1,
            "packages/ must still be credited once on unwind: {:?}",
            lane.materialized_lazy_ancestors
        );
        // `packages`, `packages/a`, `packages/a/cache`, `packages/a/cache/one.txt`, and `packages/b`
        // were visibly created (5 visible ops), while `packages/b/cache` private stage was aborted (1 aborted)!
        assert_eq!(lane.accounting.lazy_ancestors_materialized, 3);
        assert_eq!(lane.accounting.published_roots, 1); // `packages/a/cache` published!
        assert_eq!(lane.accounting.visible_completed, 5);
        assert_eq!(lane.accounting.unpublished_aborted, 1); // `packages/b/cache` stage root aborted
        assert_eq!(lane.accounting.local_completed, 6);
        assert_eq!(lane.accounting.provisional_completed, 0);
        assert_eq!(
            fs::read(target_fail.join("packages/a/cache/one.txt")).unwrap(),
            b"one"
        );
        assert!(!target_fail.join("packages/b/cache").exists());
        assert_no_stage_artifacts(&target_fail.join("packages/b"));
    }
}

#[test]
fn annealing1_p1_collapse_preflight_forwards_validate_lane_with_rebased_coords_context_and_lane_order()
 {
    use std::sync::Mutex;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct DepthCtx(Vec<String>);

    type RecordedSighting = (usize, PathBuf, PathBuf, DepthCtx, bool);

    struct ValidateGuard {
        refuse_lane: usize,
        recorded: Arc<Mutex<Vec<RecordedSighting>>>,
    }

    impl ObservationPolicy for ValidateGuard {
        type Context = DepthCtx;

        fn bind_root(
            &self,
            root: RootBinding<'_>,
        ) -> Result<RootAdmission<Self::Context>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: DepthCtx(vec![format!("root-{}", root.lane)]),
                sides: Sides {
                    source: root.source_kind == Some(Kind::Directory),
                    target: root.target_kind == Some(Kind::Directory),
                },
            })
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
            let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
            let mut next_ctx = ctx.clone();
            next_ctx.0.push(input.name.to_string_lossy().into_owned());
            let demands = SideDemands {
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
            };
            let mut d = ShapeDecision::compare(ComparisonRecipe::stat_key(), demands);
            if src_dir || tgt_dir {
                d = d.with_descent(
                    Sides {
                        source: src_dir,
                        target: tgt_dir,
                    },
                    next_ctx,
                );
            }
            Ok(d)
        }

        fn validate_lane(
            &self,
            lane: &diff_dirs_tree_inspect::observation::ObservedLane<'_, Self::Context>,
        ) -> Result<(), diff_dirs_tree_inspect::Error> {
            for e in lane.entries() {
                if e.name == "protected" {
                    let has_target_meta = e.target.is_some_and(|t| t.attributes.is_present());
                    self.recorded.lock().unwrap().push((
                        lane.lane(),
                        lane.relative().to_path_buf(),
                        e.rel.to_path_buf(),
                        lane.context().clone(),
                        has_target_meta,
                    ));
                    if lane.lane() == self.refuse_lane {
                        return Err(diff_dirs_tree_inspect::Error::Refused {
                            path: e.rel.to_path_buf(),
                            source: "protected".into(),
                        });
                    }
                }
            }
            Ok(())
        }
    }

    // Test both collapse=false and collapse=true, both lane orders [A, B] and [B, A],
    // and both serial and parallel execution when the parallel feature is enabled.
    let executions: &[diff_dirs_tree_inspect::Execution] = {
        #[cfg(feature = "parallel")]
        {
            &[
                diff_dirs_tree_inspect::Execution::Sequential,
                diff_dirs_tree_inspect::Execution::Parallel,
            ]
        }
        #[cfg(not(feature = "parallel"))]
        {
            &[diff_dirs_tree_inspect::Execution::Sequential]
        }
    };

    for &execution in executions {
        for collapse in [false, true] {
            for b_first in [false, true] {
                let s = Scratch::new(&format!("p1-validate-{collapse}-{b_first}"));
                let donor = s.path("donor");
                let target_a = s.path("target_a");
                let target_b = s.path("target_b");
                fs::create_dir(&donor).unwrap();
                fs::create_dir(&target_a).unwrap();
                fs::create_dir(&target_b).unwrap();
                if collapse {
                    write_file(donor.join("d"), b"donor-file");
                }
                write_file(donor.join("ok.txt"), b"ok");
                // Receiver A has no protected file and collapses/removes cleanly.
                write_file(target_a.join("d/a-removable"), b"drop-a");
                // Receiver B has an earlier removable sibling and a late protected child.
                write_file(target_b.join("d/a-removable"), b"must-survive");
                write_file(target_b.join("d/z/protected"), b"secret");

                let (specs, a_lane, b_lane) = if b_first {
                    (
                        vec![
                            StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
                            StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
                        ],
                        1,
                        0,
                    )
                } else {
                    (
                        vec![
                            StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
                            StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
                        ],
                        0,
                        1,
                    )
                };

                let recorded = Arc::new(Mutex::new(Vec::new()));
                let mut config = SyncStreamConfig::default();
                config.walker.execution = execution;
                let report = SyncStream::bind(
                    ValidateGuard {
                        refuse_lane: b_lane,
                        recorded: Arc::clone(&recorded),
                    },
                    MirrorEffectPolicy::default(),
                    &donor,
                    specs,
                    config,
                )
                .unwrap()
                .run_to_completion()
                .unwrap();

                assert_eq!(report.lanes[a_lane].outcome, LaneOutcome::Completed);
                assert!(
                    matches!(report.lanes[b_lane].outcome, LaneOutcome::Failed { .. }),
                    "receiver B must fail validate_lane (collapse={collapse}, b_first={b_first})"
                );

                // Verify rebased lane ID, directory relative, entry relative, inherited context, and demanded metadata!
                let recs = recorded.lock().unwrap();
                assert_eq!(
                    recs.len(),
                    1,
                    "expected exactly one validate_lane sighting of protected"
                );
                assert_eq!(
                    recs[0].0, b_lane,
                    "validate_lane must receive original lane ID"
                );
                assert_eq!(
                    recs[0].1,
                    Path::new("d/z"),
                    "validate_lane must receive rebased dir relative"
                );
                assert_eq!(
                    recs[0].2,
                    Path::new("d/z/protected"),
                    "validate_lane must receive rebased entry.rel"
                );
                assert_eq!(
                    recs[0].3,
                    DepthCtx(vec![format!("root-{b_lane}"), "d".into(), "z".into()]),
                    "validate_lane must preserve inherited Context across collapse preflight"
                );
                assert!(
                    recs[0].4,
                    "validate_lane must preserve demanded target metadata"
                );

                // Receiver B's protected file MUST survive; under collapse, earlier sibling also survives!
                assert!(target_b.join("d/z/protected").is_file());
                if collapse {
                    assert!(target_b.join("d/a-removable").is_file());
                    assert_eq!(fs::read(target_a.join("d")).unwrap(), b"donor-file");
                } else {
                    assert!(!target_a.join("d").exists());
                }
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn annealing1_special_files_fail_closed_unless_pruned_or_omitted() {
    use std::os::unix::net::UnixListener;

    // 1. Default mirror stream fails closed with EffectErrorKind::Unsupported on target-only Unix socket.
    let s = Scratch::new_socket("sf");
    let donor = s.path("d");
    let target = s.path("t");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();
    let _sock = UnixListener::bind(target.join("special")).unwrap();
    let report = SyncStream::bind(
        ObserveAll::paired_only(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        report.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    assert_eq!(
        report.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| &e.kind),
        Some(&diff_dirs_transfer_sync::EffectErrorKind::Unsupported)
    );
    assert!(target.join("special").exists());

    // 2. Pruned (`NameAdmission::Prune`) and omitted (`Assessment::Omit`) target-only sockets stay untouched!
    struct PruneOrOmitSpecial {
        prune: bool,
    }
    impl ObservationPolicy for PruneOrOmitSpecial {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::paired_only().bind_root(root)
        }
        fn names(
            &self,
            _ctx: &(),
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if self.prune && name == "special" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            if !self.prune && input.name == "special" {
                return Ok(ShapeDecision::omit());
            }
            ObserveAll::paired_only().shape(ctx, input)
        }
    }

    for prune in [true, false] {
        let s2 = Scratch::new_socket(if prune { "sk1" } else { "sk0" });
        let donor2 = s2.path("d");
        let target2 = s2.path("t");
        fs::create_dir(&donor2).unwrap();
        fs::create_dir(&target2).unwrap();
        write_file(donor2.join("normal.txt"), b"ok");
        let _sock2 = UnixListener::bind(target2.join("special")).unwrap();
        let report2 = SyncStream::bind(
            PruneOrOmitSpecial { prune },
            MirrorEffectPolicy::default(),
            &donor2,
            vec![StreamLaneSpec::writer(&target2, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(report2.lanes[0].outcome, LaneOutcome::Completed);
        assert!(target2.join("special").exists());
        assert_eq!(fs::read(target2.join("normal.txt")).unwrap(), b"ok");
    }
}

#[cfg(unix)]
#[test]
fn annealing1_p2a_retained_and_failed_remove_dir_restores_readonly_parent_mode() {
    use std::os::unix::fs::PermissionsExt;

    struct SkipOneObs;
    impl ObservationPolicy for SkipOneObs {
        type Context = ();
        fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(r)
        }
        fn names(
            &self,
            _ctx: &(),
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if name == "skipped" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(ctx, input)
        }
    }

    // 1. Retained `0550` target-only `dir/` (due to pruned `dir/skipped`):
    //    `dir/remove` is deleted, `dir/skipped` survives, `dir/` restored to `0550` (2 chmods).
    let s = Scratch::new("p2a-retained-removedir");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir_all(target.join("dir")).unwrap();
    fs::write(target.join("dir/remove"), b"bye").unwrap();
    fs::write(target.join("dir/skipped"), b"keep").unwrap();
    fs::set_permissions(target.join("dir"), fs::Permissions::from_mode(0o550)).unwrap();

    let report = SyncStream::bind(
        SkipOneObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::metadata(target.join("dir"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o550
    );
    assert_eq!(
        report.lanes[0]
            .accounting
            .progress
            .directory_permissions_set,
        2
    );
    assert!(target.join("dir/skipped").exists());
    assert!(!target.join("dir/remove").exists());
    fs::set_permissions(target.join("dir"), fs::Permissions::from_mode(0o750)).unwrap();

    // 2. Injected finalize failure on `0550` `RemoveDir` after relaxing to remove `dir/remove`:
    //    cleanup MUST restore `0550` because `WriteAccess::Relaxed` was not prematurely consumed!
    let s2 = Scratch::new("p2a-failed-removedir");
    let donor2 = s2.path("donor");
    let target2 = s2.path("target");
    fs::create_dir(&donor2).unwrap();
    fs::create_dir_all(target2.join("dir")).unwrap();
    fs::write(target2.join("dir/remove"), b"bye").unwrap();
    fs::set_permissions(target2.join("dir"), fs::Permissions::from_mode(0o550)).unwrap();

    let faults = StreamFaults::new();
    faults.inject_finalize_error("dir", "injected remove_dir finalize failure");
    let report2 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor2,
        vec![StreamLaneSpec::writer(
            &target2,
            ScopeOptions {
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(matches!(
        report2.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    assert_eq!(
        fs::metadata(target2.join("dir"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o550
    );
    fs::set_permissions(target2.join("dir"), fs::Permissions::from_mode(0o750)).unwrap();
}

#[cfg(unix)]
#[test]
fn annealing1_p2b_lazy_ancestor_under_readonly_parent_relaxes_lazily_and_restores_with_zero_cost_when_unmatched()
 {
    use std::os::unix::fs::PermissionsExt;

    struct LazyPkgObs;
    impl ObservationPolicy for LazyPkgObs {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(ctx, input)
        }
    }

    struct LazyPkgEffect {
        cache_mode: CreateMode,
    }
    impl EffectPolicy<()> for LazyPkgEffect {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let s = builder.entry_summary(idx);
                let name = builder.entry(idx).name.to_os_string();
                let rel = builder.entry(idx).rel.to_path_buf();
                match s.source_kind {
                    SourceObservation::Observed(Available::Present(Kind::Directory)) => match s
                        .target_kind
                    {
                        Available::Present(Kind::Directory) => builder.keep_dir(idx, (), None)?,
                        Available::Absent => {
                            if name == "cache" {
                                builder.create_dir(idx, self.cache_mode, ())?;
                            } else if rel.starts_with("packages") {
                                builder.create_if_needed(idx, ())?;
                            } else {
                                builder.create_dir(idx, CreateMode::Default, ())?;
                            }
                        }
                        _ => builder.keep(idx)?,
                    },
                    SourceObservation::Observed(Available::Present(Kind::File)) => {
                        if rel.components().any(|c| c.as_os_str() == "cache") {
                            builder.create_leaf(idx)?;
                        } else {
                            builder.keep(idx)?;
                        }
                    }
                    _ => builder.keep(idx)?,
                }
            }
            Ok(())
        }
    }

    // 1. ZERO-COST INVARIANT: unmatched `CreateIfNeeded` under `0550 packages/` performs 0 chmods!
    let s_unmatched = Scratch::new("p2b-lazy-unmatched");
    let donor_u = s_unmatched.path("donor");
    let target_u = s_unmatched.path("target");
    write_file(
        donor_u.join("packages/nohit/deep/skip.txt"),
        b"never-copied",
    );
    fs::create_dir_all(target_u.join("packages")).unwrap();
    fs::set_permissions(target_u.join("packages"), fs::Permissions::from_mode(0o550)).unwrap();

    let report_u = SyncStream::bind(
        LazyPkgObs,
        LazyPkgEffect {
            cache_mode: CreateMode::Default,
        },
        &donor_u,
        vec![StreamLaneSpec::writer(&target_u, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(report_u.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        report_u.lanes[0]
            .accounting
            .progress
            .directory_permissions_set,
        0,
        "unmatched CreateIfNeeded under 0550 parent MUST do zero chmods"
    );
    assert_eq!(report_u.lanes[0].accounting.lazy_ancestors_materialized, 0);
    assert!(!target_u.join("packages/nohit").exists());
    assert_eq!(
        fs::metadata(target_u.join("packages"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o550
    );
    fs::set_permissions(target_u.join("packages"), fs::Permissions::from_mode(0o750)).unwrap();

    // 2. MATERIALIZED: existing `0550 packages/` + unmatched `packages/nohit/` + materialized
    //    `packages/app/cache/data.txt` (both VisibleDirect and RequirePrivate)!
    for (tag, cache_mode) in [
        ("visible", CreateMode::Default),
        ("private", CreateMode::RequirePrivate),
    ] {
        let s = Scratch::new(&format!("p2b-lazy-hit-{tag}"));
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("packages/nohit/skip.txt"), b"skip");
        write_file(donor.join("packages/app/cache/data.txt"), b"cached-payload");
        // Use 0o700 donor directory modes so `mkdir` needs zero umask-compensating chmods
        // under any standard umask (000/022/077), isolating `directory_permissions_set == 2`
        // to the 0550 `packages/` parent's lazy relax + restore.
        fs::set_permissions(
            donor.join("packages/app"),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        fs::set_permissions(
            donor.join("packages/app/cache"),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        fs::create_dir_all(target.join("packages")).unwrap();
        fs::set_permissions(target.join("packages"), fs::Permissions::from_mode(0o550)).unwrap();

        let report = SyncStream::bind(
            LazyPkgObs,
            LazyPkgEffect { cache_mode },
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "tag={tag}");
        assert!(!target.join("packages/nohit").exists());
        assert_eq!(
            fs::read(target.join("packages/app/cache/data.txt")).unwrap(),
            b"cached-payload"
        );
        assert_eq!(
            fs::metadata(target.join("packages"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o550,
            "0550 parent must be restored on Finish (tag={tag})"
        );
        assert_eq!(
            fs::metadata(target.join("packages/app"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700,
            "materialized lazy ancestor preserves 0700 mode (tag={tag})"
        );
        assert_eq!(
            fs::metadata(target.join("packages/app/cache"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700,
            "created cache directory preserves 0700 mode (tag={tag})"
        );
        assert_eq!(lane.accounting.lazy_ancestors_materialized, 1);
        assert_eq!(
            lane.materialized_lazy_ancestors,
            vec![PathBuf::from("packages/app")]
        );
        assert_eq!(lane.accounting.progress.directory_permissions_set, 2);
        fs::set_permissions(target.join("packages"), fs::Permissions::from_mode(0o750)).unwrap();
    }

    // 3. CLEANUP / DROP: failure after lazy materialization restores `0550 packages/`!
    let s_fail = Scratch::new("p2b-lazy-cleanup");
    let donor_f = s_fail.path("donor");
    let target_f = s_fail.path("target");
    write_file(donor_f.join("packages/app/cache/bad.txt"), b"fail");
    fs::create_dir_all(target_f.join("packages")).unwrap();
    fs::set_permissions(target_f.join("packages"), fs::Permissions::from_mode(0o550)).unwrap();

    let faults = StreamFaults::new();
    faults.inject_write_error("packages/app/cache/bad.txt", "boom");
    let report_f = SyncStream::bind(
        LazyPkgObs,
        LazyPkgEffect {
            cache_mode: CreateMode::Default,
        },
        &donor_f,
        vec![StreamLaneSpec::writer(
            &target_f,
            ScopeOptions {
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        report_f.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    assert_eq!(
        fs::metadata(target_f.join("packages"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o550,
        "0550 parent must be restored on Cleanup unwind"
    );
    fs::set_permissions(target_f.join("packages"), fs::Permissions::from_mode(0o750)).unwrap();

    // Also verify Drop backstop restores `0550 packages/` if dropped mid-stream!
    let s_drop = Scratch::new("p2b-lazy-drop");
    let donor_d = s_drop.path("donor");
    let target_d = s_drop.path("target");
    write_file(donor_d.join("packages/app/cache/file.txt"), b"data");
    fs::create_dir_all(target_d.join("packages")).unwrap();
    fs::set_permissions(target_d.join("packages"), fs::Permissions::from_mode(0o550)).unwrap();
    {
        let mut sync = SyncStream::bind(
            LazyPkgObs,
            LazyPkgEffect {
                cache_mode: CreateMode::Default,
            },
            &donor_d,
            vec![StreamLaneSpec::writer(&target_d, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap();
        // Step until `packages/app/cache/file.txt` exists (parent `packages/` is relaxed in-flight).
        while !target_d.join("packages/app/cache/file.txt").exists() {
            assert!(sync.step_once().unwrap());
        }
        assert!(
            sync.is_pinned(),
            "relaxed 0550 parent via lazy lease must report pinned"
        );
        // Drop `sync` before finishing `packages/`.
    }
    assert_eq!(
        fs::metadata(target_d.join("packages"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o550,
        "0550 parent must be restored on early Drop"
    );
    fs::set_permissions(target_d.join("packages"), fs::Permissions::from_mode(0o750)).unwrap();
}

#[test]
fn annealing1_p3_clear_overlapping_active_donor_reader_rejected_unless_opted_in() {
    struct ClearAndReadObs;
    impl ObservationPolicy for ClearAndReadObs {
        type Context = ();
        fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: if r.lane == 0 {
                    Sides::TARGET_ONLY
                } else {
                    Sides::BOTH
                },
            })
        }
        fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(c, i)
        }
    }

    let s = Scratch::new("p3-donor-overlap");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();

    // 1. `[clear(S), mirror(S -> T)]` MUST fail bind under default config!
    let res_mirror = SyncStream::bind(
        ClearAndReadObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::clear(&donor, ScopeOptions::default()),
            StreamLaneSpec::writer(&target, ScopeOptions::default()),
        ],
        SyncStreamConfig::default(),
    );
    assert!(
        res_mirror.is_err(),
        "[clear(S), mirror(S -> T)] must be rejected by default"
    );

    // 2. `[clear(S), read_only(T)]` where `read_only` reads `S` (`sides.source == true`) MUST fail bind!
    let res_ro = SyncStream::bind(
        ClearAndReadObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::clear(&donor, ScopeOptions::default()),
            StreamLaneSpec::read_only(&target),
        ],
        SyncStreamConfig::default(),
    );
    assert!(
        res_ro.is_err(),
        "[clear(S), read_only(T)] reading source must be rejected by default"
    );

    // 3. Explicit `allow_overlapping_roots = true` preserves caller opt-in.
    let res_optin = SyncStream::bind(
        ClearAndReadObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::clear(&donor, ScopeOptions::default()),
            StreamLaneSpec::writer(&target, ScopeOptions::default()),
        ],
        SyncStreamConfig::default().with_allow_overlapping_roots(true),
    );
    assert!(
        res_optin.is_ok(),
        "explicit allow_overlapping_roots must still succeed"
    );

    // 4. Standalone `clear(T)` (with dummy source `T` and `TARGET_ONLY`) STILL succeeds!
    struct TargetOnlyObs;
    impl ObservationPolicy for TargetOnlyObs {
        type Context = ();
        fn bind_root(&self, _r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::TARGET_ONLY,
            })
        }
        fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(c, i)
        }
    }
    let res_standalone = SyncStream::bind(
        TargetOnlyObs,
        MirrorEffectPolicy::default(),
        &target,
        vec![StreamLaneSpec::clear(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    );
    assert!(
        res_standalone.is_ok(),
        "standalone clear(T) must still succeed"
    );
}

#[test]
fn annealing1_pinned_prune_guard_blocks_incomplete_stage_publication_but_allows_visible_prune_and_scoped_copy()
 {
    // 1. Inside `PrivateStage` (`expand=false`) and `ExpandStage` (`expand=true`):
    //    `prune_pending_children(0)` MUST return 0 and the full tree publishes cleanly!
    for expand in [false, true] {
        let s = Scratch::new(&format!("pinned-prune-{expand}"));
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("d/sub/deep/file"), b"data");
        fs::create_dir(&target).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        }
        if expand {
            fs::write(target.join("d"), b"old").unwrap();
        }
        let opt = ScopeOptions {
            publication: PublicationPolicy::RequirePrivate,
            ..ScopeOptions::default()
        };
        let mut sync = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, opt)],
            SyncStreamConfig::default(),
        )
        .unwrap();
        // Step 1: visit root `""`, queue `d`.
        assert!(sync.step_once().unwrap());
        // Step 2: enter `d` (`PrivateStage` / `ExpandStage`), queue `d/sub`.
        assert!(sync.step_once().unwrap());
        assert_eq!(
            sync.prune_pending_children(0),
            0,
            "prune_pending_children MUST refuse inside unpublished stage (expand={expand})"
        );
        // Step 3: enter `d/sub` (nested `inside_private`), queue `d/sub/deep`.
        assert!(sync.step_once().unwrap());
        assert_eq!(
            sync.prune_pending_children(0),
            0,
            "prune_pending_children MUST refuse inside nested inside_private child (expand={expand})"
        );

        let r = sync.run_to_completion().unwrap();
        assert_eq!(r.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(r.lanes[0].last_coverage, Some(Coverage::Complete));
        assert!(target.join("d").is_dir());
        assert_eq!(fs::read(target.join("d/sub/deep/file")).unwrap(), b"data");
    }

    // 2. Pruning an unentered pending child from a `Visible` parent BEFORE entering it STILL works!
    let s_vis = Scratch::new("visible-prune-before-enter");
    let donor_v = s_vis.path("donor");
    let target_v = s_vis.path("target");
    write_file(donor_v.join("d/sub/file"), b"data");
    fs::create_dir(&target_v).unwrap();
    fs::write(target_v.join("d"), b"old-leaf").unwrap();
    let mut sync_v = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor_v,
        vec![StreamLaneSpec::writer(&target_v, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();
    assert!(sync_v.step_once().unwrap()); // Visit root `""` (Visible), queue unentered `d`
    assert_eq!(sync_v.prune_pending_children(0), 1);
    let rv = sync_v.run_to_completion().unwrap();
    assert_eq!(rv.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        rv.lanes[0].last_coverage,
        Some(Coverage::Partial { pruned_children: 1 })
    );
    assert_eq!(fs::read(target_v.join("d")).unwrap(), b"old-leaf");

    // 3. Legitimate scoped copy (`names()` pruning `skipped` inside `RequirePrivate` / `Expand`)
    //    MUST still succeed and publish the selected subset!
    struct PruneSkippedObs;
    impl ObservationPolicy for PruneSkippedObs {
        type Context = ();
        fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(r)
        }
        fn names(
            &self,
            _ctx: &(),
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if name == "skipped" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }
        fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(c, i)
        }
    }
    for expand in [false, true] {
        let s_sc = Scratch::new(&format!("scoped-private-{expand}"));
        let donor_sc = s_sc.path("donor");
        let target_sc = s_sc.path("target");
        write_file(donor_sc.join("d/keep/file"), b"kept");
        write_file(donor_sc.join("d/skipped/file"), b"excluded");
        fs::create_dir(&target_sc).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target_sc, fs::Permissions::from_mode(0o755)).unwrap();
        }
        if expand {
            fs::write(target_sc.join("d"), b"old").unwrap();
        }
        let r_sc = SyncStream::bind(
            PruneSkippedObs,
            MirrorEffectPolicy::default(),
            &donor_sc,
            vec![StreamLaneSpec::writer(
                &target_sc,
                ScopeOptions {
                    publication: PublicationPolicy::RequirePrivate,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(r_sc.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(fs::read(target_sc.join("d/keep/file")).unwrap(), b"kept");
        assert!(!target_sc.join("d/skipped").exists());
    }
}

#[cfg(feature = "experimental-continuation")]
#[test]
fn annealing1_continuation_parts_v6_child_validation_report_snapshot_and_next_step_pinned() {
    let s = Scratch::new("c1-continuation");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("a_paired/inside.txt"), b"inside");
    write_file(donor.join("b_new/file.txt"), b"new-file");
    fs::create_dir_all(target.join("a_paired")).unwrap();

    let mut q = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Unvisited root is not entering a pending child yet.
    assert!(!q.next_step_would_enter_pinned());
    // Step 1: visits root, queues `a_paired` (Visible, popped first) and `b_new` (CreateDir).
    assert!(q.step_once().unwrap());
    assert!(
        !q.next_step_would_enter_pinned(),
        "next pending child a_paired is Visible"
    );

    // Pause at root and verify `PartsV6::validate()` rejects bad child names and mismatched relatives!
    let PauseStatus::Paused(parts) = q.pause().unwrap() else {
        panic!("root must be quiescent");
    };
    assert!(parts.validate().is_ok());

    let mut bad_rel = parts.clone();
    bad_rel.frames[0].pending_children[0].relative = PathBuf::from("other");
    assert!(
        bad_rel.validate().is_err(),
        "PartsV6::validate must reject mismatched pending_child.relative"
    );

    for bad_name in ["", ".", "..", "nested/slash", "/abs"] {
        let mut bad = parts.clone();
        bad.frames[0].pending_children[0].name = std::ffi::OsString::from(bad_name);
        bad.frames[0].pending_children[0].relative = PathBuf::from(bad_name);
        assert!(
            bad.validate().is_err(),
            "PartsV6::validate must reject non-basename pending_child.name {bad_name:?}"
        );
    }

    // Step 2: enters `a_paired` and copies `a_paired/inside.txt`.
    assert!(q.step_once().unwrap());
    // Non-consuming `report_snapshot()` folds open frame progress truthfully BEFORE Step::Finish!
    let mid = q.report_snapshot();
    assert_eq!(mid.lanes[0].accounting.visible_completed, 1);
    assert_eq!(mid.lanes[0].accounting.progress.files_copied, 1);

    // Step 3: finishes `a_paired`; next pending child is now `b_new` (`CreateDir` -> pinned!).
    assert!(q.step_once().unwrap());
    assert!(
        q.next_step_would_enter_pinned(),
        "next pending child b_new is CreateDir (pinned)"
    );

    // Step 4: enters `b_new`, creates dir + copies `b_new/file.txt` (still open on stack!).
    assert!(q.step_once().unwrap());
    assert!(q.is_pinned());
    let busy_snap = q.report_snapshot();
    assert!(busy_snap.lanes[0].accounting.visible_completed >= 3);
    assert_eq!(busy_snap.lanes[0].accounting.progress.files_copied, 2);
    assert_eq!(
        busy_snap.lanes[0].accounting.progress.directories_created,
        1
    );

    let done = q.run_to_completion().unwrap();
    assert_eq!(done.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(target.join("a_paired/inside.txt")).unwrap(),
        b"inside"
    );
    assert_eq!(
        fs::read(target.join("b_new/file.txt")).unwrap(),
        b"new-file"
    );

    // Verify `report_snapshot()` keeps unpublished `PrivateStage` work out of `visible_completed`!
    let s_priv = Scratch::new("c1-snapshot-private");
    let donor_p = s_priv.path("donor");
    let target_p = s_priv.path("target");
    write_file(donor_p.join("d/file.txt"), b"private-data");
    fs::create_dir(&target_p).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&target_p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut sync_p = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor_p,
        vec![StreamLaneSpec::writer(
            &target_p,
            ScopeOptions {
                publication: PublicationPolicy::RequirePrivate,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap();
    assert!(sync_p.step_once().unwrap()); // root
    assert!(sync_p.next_step_would_enter_pinned());
    assert!(sync_p.step_once().unwrap()); // enters PrivateStage `d`, stages `file.txt`
    let priv_snap = sync_p.report_snapshot();
    assert_eq!(
        priv_snap.lanes[0].accounting.visible_completed, 0,
        "unpublished PrivateStage must report 0 visible_completed in report_snapshot"
    );
    assert_eq!(priv_snap.lanes[0].accounting.progress.files_copied, 0);
    assert!(priv_snap.lanes[0].accounting.provisional_completed >= 2);
    assert_eq!(
        priv_snap.lanes[0].accounting.local_completed,
        priv_snap.lanes[0].accounting.visible_completed
            + priv_snap.lanes[0].accounting.provisional_completed
            + priv_snap.lanes[0].accounting.unpublished_aborted
    );
    let done_p = sync_p.run_to_completion().unwrap();
    assert_eq!(done_p.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        fs::read(target_p.join("d/file.txt")).unwrap(),
        b"private-data"
    );
}

#[cfg(all(feature = "parallel", feature = "experimental-continuation"))]
#[test]
fn annealing1_quiescent_resume_forces_seal_target_prefetch_for_writers() {
    let s = Scratch::new("c1-resume-prefetch-seal");
    let donor = s.path("donor");
    let target = s.path("target");
    for name in ["a", "b", "c", "d"] {
        write_file(donor.join(format!("{name}/file.txt")), b"donor-new");
        write_file(target.join(format!("{name}/file.txt")), b"target-old");
    }

    let mut q = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();
    assert!(q.step_once().unwrap());
    let PauseStatus::Paused(parts) = q.pause().unwrap() else {
        panic!("expected paused");
    };
    drop(q);

    // Caller deliberately passes `prefetch: Some(...)` with `seal_target_prefetch: false`;
    // `QuiescentSync::resume` MUST force `seal_target_prefetch = true` for writer lanes!
    let pool = Arc::new(
        rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap(),
    );
    let limits = diff_dirs_tree_compare::ParallelLimits::for_pool(&pool);
    let walker_cfg = diff_dirs_tree_compare::WalkerConfig {
        execution: diff_dirs_tree_inspect::Execution::Parallel,
        prefetch: Some(limits),
        prefetch_pool: Some(pool),
        seal_target_prefetch: false,
        ..diff_dirs_tree_compare::WalkerConfig::default()
    };
    let resumed = QuiescentSync::resume(
        parts,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        walker_cfg,
    )
    .unwrap();
    let report = resumed.run_to_completion().unwrap();
    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        report.metrics.prefetch.peak_speculative, 0,
        "writer resume must seal target-observing speculative prefetch"
    );
    assert_eq!(
        report.metrics.prefetch.cache_hits, 0,
        "sealed target walk must have 0 speculative prefetch cache hits"
    );
    for name in ["a", "b", "c", "d"] {
        assert_eq!(
            fs::read(target.join(format!("{name}/file.txt"))).unwrap(),
            b"donor-new"
        );
    }
}

#[cfg(target_os = "linux")]
mod xattr_sync_tests {
    use super::*;
    use diff_dirs_transfer_sync::{XattrNamespace, XattrObservation, XattrSet, XattrSyncPolicy};
    use diff_dirs_tree_inspect::{read_xattrs_nofollow, xattrs_equal};
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, symlink};
    use std::time::{Duration, UNIX_EPOCH};

    fn set_xattr(path: &Path, name: &[u8], val: &[u8]) {
        let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let c_name = CString::new(name).unwrap();
        let val_ptr = if val.is_empty() {
            std::ptr::null()
        } else {
            val.as_ptr().cast::<libc::c_void>()
        };
        // SAFETY: valid NUL-terminated strings and valid byte slice pointer/length.
        let rc =
            unsafe { libc::lsetxattr(c_path.as_ptr(), c_name.as_ptr(), val_ptr, val.len(), 0) };
        assert_eq!(
            rc,
            0,
            "lsetxattr({path:?}, {:?}) failed: {}",
            String::from_utf8_lossy(name),
            std::io::Error::last_os_error()
        );
    }

    fn get_user_xattrs(path: &Path) -> XattrSet {
        match read_xattrs_nofollow(path, XattrNamespace::UserOnly).unwrap() {
            XattrObservation::Supported(set) => set,
            XattrObservation::Unsupported => panic!("expected Btrfs xattr support on {path:?}"),
        }
    }

    fn set_fixed_mtime(path: &Path) {
        let ts = UNIX_EPOCH + Duration::from_secs(1_750_000_000);
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(ts).unwrap();
    }

    #[test]
    fn xattrs_preserved_across_create_replace_expand_and_private_staged_tiers() {
        let s = Scratch::new("xattr-full-lifecycle");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        // 1. CreateLeaf (including read-only 0o444 file)
        write_file(donor.join("fresh.txt"), b"fresh-bytes");
        set_xattr(&donor.join("fresh.txt"), b"user.test", b"fresh-val");
        set_xattr(&donor.join("fresh.txt"), b"user.mime", b"text/plain");
        set_mode(donor.join("fresh.txt"), 0o444);

        // 2. ReplaceLeaf (DirectReplace and AtomicStagedReplace)
        write_file(donor.join("replace.txt"), b"new-content-longer");
        set_xattr(&donor.join("replace.txt"), b"user.test", b"replaced-val");
        write_file(target.join("replace.txt"), b"old");
        set_xattr(&target.join("replace.txt"), b"user.stale", b"should-vanish");

        let atomic_donor = s.path("atomic_donor");
        let atomic_target = s.path("atomic_target");
        write_file(atomic_donor.join("a.txt"), b"atomic-new-bytes");
        set_xattr(&atomic_donor.join("a.txt"), b"user.test", b"atomic-val");
        write_file(atomic_target.join("a.txt"), b"old");
        set_xattr(&atomic_target.join("a.txt"), b"user.stale", b"atomic-stale");
        let atomic_rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_replace_mode(ReplaceMode::AtomicStagedReplace)
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            &atomic_donor,
            vec![StreamLaneSpec::writer(
                &atomic_target,
                ScopeOptions::default()
                    .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(atomic_rep.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            get_user_xattrs(&atomic_target.join("a.txt")).get(b"user.test"),
            Some(b"atomic-val".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&atomic_target.join("a.txt")).get(b"user.stale"),
            None
        );

        // 3. CreateDir (VisibleDirect, including read-only 0o550 dir)
        fs::create_dir(donor.join("ro_dir")).unwrap();
        write_file(donor.join("ro_dir/inner.txt"), b"inner");
        set_xattr(&donor.join("ro_dir/inner.txt"), b"user.test", b"inner-val");
        set_xattr(&donor.join("ro_dir"), b"user.dir", b"ro-dir-val");
        set_mode(donor.join("ro_dir"), 0o550);

        // 4. Expand (target leaf -> donor dir with xattrs & 0o550 mode)
        fs::create_dir(donor.join("expand_me")).unwrap();
        write_file(donor.join("expand_me/child.txt"), b"expanded-child");
        set_xattr(
            &donor.join("expand_me/child.txt"),
            b"user.mime",
            b"application/octet-stream",
        );
        set_xattr(&donor.join("expand_me"), b"user.test", b"expanded-dir");
        set_mode(donor.join("expand_me"), 0o550);
        write_file(target.join("expand_me"), b"was-a-file");

        let report = SyncStream::bind(
            ObserveAll::including_one_sided().with_xattrs(XattrNamespace::UserOnly),
            MirrorEffectPolicy::default()
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions::default()
                    .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);

        // Verify CreateLeaf (0o444 + xattrs)
        assert_eq!(get_mode(target.join("fresh.txt")), 0o444);
        assert_eq!(
            get_user_xattrs(&target.join("fresh.txt")).get(b"user.test"),
            Some(b"fresh-val".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target.join("fresh.txt")).get(b"user.mime"),
            Some(b"text/plain".as_slice())
        );

        // Verify ReplaceLeaf (new xattr set, old stale xattr gone)
        assert_eq!(
            get_user_xattrs(&target.join("replace.txt")).get(b"user.test"),
            Some(b"replaced-val".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target.join("replace.txt")).get(b"user.stale"),
            None
        );

        // Verify CreateDir (0o550 + dir & child xattrs)
        assert_eq!(get_mode(target.join("ro_dir")), 0o550);
        assert_eq!(
            get_user_xattrs(&target.join("ro_dir")).get(b"user.dir"),
            Some(b"ro-dir-val".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target.join("ro_dir/inner.txt")).get(b"user.test"),
            Some(b"inner-val".as_slice())
        );

        // Verify Expand (0o550 + dir & child xattrs)
        assert_eq!(get_mode(target.join("expand_me")), 0o550);
        assert_eq!(
            get_user_xattrs(&target.join("expand_me")).get(b"user.test"),
            Some(b"expanded-dir".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target.join("expand_me/child.txt")).get(b"user.mime"),
            Some(b"application/octet-stream".as_slice())
        );

        // Restore writable modes before TempDir cleanup
        set_mode(donor.join("ro_dir"), 0o755);
        set_mode(donor.join("expand_me"), 0o755);
        set_mode(target.join("ro_dir"), 0o755);
        set_mode(target.join("expand_me"), 0o755);

        // 5. PrivateStaged Tier 1 (0o700 parent, supports 0o550 payload root) and Tier 2 (0o755 parent, 0o755 payload root)
        let priv_donor = s.path("priv_donor");
        fs::create_dir(&priv_donor).unwrap();
        fs::create_dir(priv_donor.join("sub")).unwrap();
        write_file(priv_donor.join("sub/f.txt"), b"private-payload");
        set_xattr(&priv_donor.join("sub/f.txt"), b"user.mime", b"text/x-priv");
        set_xattr(&priv_donor.join("sub"), b"user.test", b"priv-sub-dir");
        set_xattr(&priv_donor, b"user.root", b"priv-root-dir");

        // Tier 1: existing 0o700 target parent + 0o550 sub payload root
        let t1_target = s.path("t1_target");
        fs::create_dir(&t1_target).unwrap();
        set_mode(&t1_target, 0o700);
        set_mode(priv_donor.join("sub"), 0o550);

        let mut t1_opts = ScopeOptions::default()
            .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly))
            .with_conform_existing_root_xattrs(true);
        t1_opts.publication = PublicationPolicy::RequirePrivate;
        let t1_rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_publication_policy(PublicationPolicy::RequirePrivate)
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            &priv_donor,
            vec![StreamLaneSpec::writer(&t1_target, t1_opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(t1_rep.lanes[0].outcome, LaneOutcome::Completed);
        assert!(t1_rep.lanes[0].accounting.published_roots >= 1);
        assert_eq!(
            get_user_xattrs(&t1_target).get(b"user.root"),
            Some(b"priv-root-dir".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&t1_target.join("sub")).get(b"user.test"),
            Some(b"priv-sub-dir".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&t1_target.join("sub/f.txt")).get(b"user.mime"),
            Some(b"text/x-priv".as_slice())
        );
        assert_eq!(get_mode(t1_target.join("sub")), 0o550);

        // Tier 2: 0o755 parent + 0o755 sub
        set_mode(priv_donor.join("sub"), 0o755);
        set_mode(t1_target.join("sub"), 0o755);
        let t2_parent = s.path("t2_parent");
        fs::create_dir(&t2_parent).unwrap();
        set_mode(&t2_parent, 0o755);
        let t2_target = t2_parent.join("t2_target");

        let mut t2_opts = ScopeOptions::default()
            .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly));
        t2_opts.publication = PublicationPolicy::RequirePrivate;
        let t2_rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_publication_policy(PublicationPolicy::RequirePrivate)
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            &priv_donor,
            vec![StreamLaneSpec::writer(&t2_target, t2_opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(t2_rep.lanes[0].outcome, LaneOutcome::Completed);
        assert!(t2_rep.lanes[0].accounting.published_roots >= 1);
        assert_eq!(
            get_user_xattrs(&t2_target).get(b"user.root"),
            Some(b"priv-root-dir".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&t2_target.join("sub")).get(b"user.test"),
            Some(b"priv-sub-dir".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&t2_target.join("sub/f.txt")).get(b"user.mime"),
            Some(b"text/x-priv".as_slice())
        );
    }

    #[test]
    fn equal_files_and_paired_dirs_conform_xattrs_in_place_without_recloning() {
        let s = Scratch::new("xattr-conform-in-place");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        // Paired regular file with IDENTICAL size, mtime, and bytes, but DIFFERENT xattrs (+ stale user.old!)
        write_file(donor.join("same.txt"), b"identical-content");
        write_file(target.join("same.txt"), b"identical-content");
        set_fixed_mtime(&donor.join("same.txt"));
        set_fixed_mtime(&target.join("same.txt"));
        set_xattr(&donor.join("same.txt"), b"user.test", b"new-val");
        set_xattr(&donor.join("same.txt"), b"user.mime", b"text/markdown");
        set_xattr(&target.join("same.txt"), b"user.test", b"old-val");
        set_xattr(
            &target.join("same.txt"),
            b"user.old",
            b"stale-must-be-removed",
        );

        // Paired read-only (0o444) regular file with IDENTICAL content/mtime but stale xattr
        write_file(donor.join("ro_same.txt"), b"ro-identical");
        write_file(target.join("ro_same.txt"), b"ro-identical");
        set_fixed_mtime(&donor.join("ro_same.txt"));
        set_fixed_mtime(&target.join("ro_same.txt"));
        set_xattr(&donor.join("ro_same.txt"), b"user.test", b"ro-updated");
        set_xattr(&target.join("ro_same.txt"), b"user.old", b"ro-stale");
        set_mode(donor.join("ro_same.txt"), 0o444);
        set_mode(target.join("ro_same.txt"), 0o444);

        // Paired directory (0o550) with differing xattrs + stale xattr
        fs::create_dir(donor.join("paired_dir")).unwrap();
        fs::create_dir(target.join("paired_dir")).unwrap();
        set_xattr(&donor.join("paired_dir"), b"user.dir_tag", b"v2");
        set_xattr(&target.join("paired_dir"), b"user.dir_tag", b"v1");
        set_xattr(&target.join("paired_dir"), b"user.dir_stale", b"remove-me");
        set_mode(donor.join("paired_dir"), 0o550);
        set_mode(target.join("paired_dir"), 0o550);

        let ino_same_before = fs::symlink_metadata(target.join("same.txt")).unwrap().ino();
        let ino_ro_before = fs::symlink_metadata(target.join("ro_same.txt"))
            .unwrap()
            .ino();

        // First verify SelectionBuilder::preview plans PlannedAction::ConformXattrs(UserOnly)!
        {
            let mut preview_walker = Walker::bind_roots(
                ObserveAll::paired_only(),
                &donor,
                vec![LaneSpec::new(&target)],
            )
            .unwrap();
            let mut planned = Vec::new();
            let eff = MirrorEffectPolicy::default()
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly));
            while let Some(step) = preview_walker.next_step().unwrap() {
                if let Step::Group(mut visit) = step {
                    if visit.relative().as_os_str().is_empty() {
                        let lane = visit.lane_mut(0).unwrap();
                        let preview = SelectionBuilder::preview(lane, &eff).unwrap();
                        let obs = visit.lane(0).unwrap();
                        for (slot_idx, action) in preview.ops {
                            planned.push((obs.entry(slot_idx).rel.to_path_buf(), action));
                        }
                    }
                    visit.commit_default();
                }
            }
            assert!(
                planned.contains(&(
                    PathBuf::from("same.txt"),
                    PlannedAction::ConformXattrs(XattrNamespace::UserOnly)
                )),
                "expected PlannedAction::ConformXattrs on same.txt, got {planned:?}"
            );
            assert!(
                planned.contains(&(
                    PathBuf::from("ro_same.txt"),
                    PlannedAction::ConformXattrs(XattrNamespace::UserOnly)
                )),
                "expected PlannedAction::ConformXattrs on ro_same.txt, got {planned:?}"
            );
            assert!(
                planned.contains(&(
                    PathBuf::from("paired_dir"),
                    PlannedAction::KeepDir {
                        desired_mode: None,
                        conform_xattrs: Some(XattrNamespace::UserOnly),
                    }
                )),
                "expected PlannedAction::KeepDir with conform_xattrs on paired_dir, got {planned:?}"
            );
        }

        // Now run live SyncStream and prove ZERO file copies/reflinks and IDENTICAL inodes!
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions::default()
                    .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            report.lanes[0].accounting.progress.files_copied, 0,
            "must not re-copy equal files"
        );
        assert_eq!(
            report.lanes[0].accounting.progress.files_reflinked, 0,
            "must not re-reflink equal files"
        );
        assert_eq!(
            report.lanes[0].accounting.xattrs_conformed, 3,
            "expected same.txt, ro_same.txt, and paired_dir to be conformed in-place"
        );

        assert_eq!(
            fs::symlink_metadata(target.join("same.txt")).unwrap().ino(),
            ino_same_before
        );
        assert_eq!(
            fs::symlink_metadata(target.join("ro_same.txt"))
                .unwrap()
                .ino(),
            ino_ro_before
        );
        assert_eq!(get_mode(target.join("ro_same.txt")), 0o444);
        assert_eq!(get_mode(target.join("paired_dir")), 0o550);

        let same_xs = get_user_xattrs(&target.join("same.txt"));
        assert_eq!(same_xs.get(b"user.test"), Some(b"new-val".as_slice()));
        assert_eq!(same_xs.get(b"user.mime"), Some(b"text/markdown".as_slice()));
        assert_eq!(
            same_xs.get(b"user.old"),
            None,
            "stale user.old must be removed"
        );

        let ro_xs = get_user_xattrs(&target.join("ro_same.txt"));
        assert_eq!(ro_xs.get(b"user.test"), Some(b"ro-updated".as_slice()));
        assert_eq!(ro_xs.get(b"user.old"), None);

        let dir_xs = get_user_xattrs(&target.join("paired_dir"));
        assert_eq!(dir_xs.get(b"user.dir_tag"), Some(b"v2".as_slice()));
        assert_eq!(dir_xs.get(b"user.dir_stale"), None);

        set_mode(donor.join("paired_dir"), 0o755);
        set_mode(target.join("paired_dir"), 0o755);
    }

    #[test]
    fn symlink_nofollow_and_disabled_policy_zero_xattr_io() {
        let s = Scratch::new("xattr-symlink-and-disabled");
        let donor = s.path("donor");
        let target_be = s.path("target_best_effort");
        let target_req = s.path("target_require");
        let target_dis = s.path("target_disabled");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target_be).unwrap();
        fs::create_dir(&target_req).unwrap();
        fs::create_dir(&target_dis).unwrap();

        let outside_ref = s.path("outside_referent.txt");
        write_file(&outside_ref, b"external-referent");
        set_xattr(&outside_ref, b"user.ref", b"must-stay-untouched");

        write_file(donor.join("f.txt"), b"data");
        set_fixed_mtime(&donor.join("f.txt"));
        set_xattr(&donor.join("f.txt"), b"user.test", b"donor-val");
        symlink(&outside_ref, donor.join("ext_link")).unwrap();

        // Target for Disabled has identical file with different xattr that MUST NOT be touched!
        write_file(target_dis.join("f.txt"), b"data");
        set_fixed_mtime(&target_dis.join("f.txt"));
        set_xattr(&target_dis.join("f.txt"), b"user.existing", b"untouched");

        // 1. BestEffort succeeds on symlink without touching outside referent's xattrs.
        let rep_be = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_xattr_policy(XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly)),
            &donor,
            vec![StreamLaneSpec::writer(
                &target_be,
                ScopeOptions::default()
                    .with_xattr_policy(XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly)),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(rep_be.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            fs::read_link(target_be.join("ext_link")).unwrap(),
            outside_ref
        );
        assert_eq!(
            get_user_xattrs(&outside_ref).get(b"user.ref"),
            Some(b"must-stay-untouched".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target_be.join("f.txt")).get(b"user.test"),
            Some(b"donor-val".as_slice())
        );

        // 2. Require also handles ordinary symlink honestly without following referent.
        let rep_req = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            &donor,
            vec![StreamLaneSpec::writer(
                &target_req,
                ScopeOptions::default()
                    .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(rep_req.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            get_user_xattrs(&outside_ref).get(b"user.ref"),
            Some(b"must-stay-untouched".as_slice())
        );

        // 3. Disabled performs ZERO xattr reads and ZERO xattr writes!
        let rep_dis = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target_dis, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(rep_dis.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(rep_dis.metrics.observation.donor_xattr_acquisitions, 0);
        assert_eq!(rep_dis.metrics.observation.target_xattr_acquisitions, 0);
        assert_eq!(rep_dis.lanes[0].accounting.xattrs_conformed, 0);
        assert_eq!(
            get_user_xattrs(&target_dis.join("f.txt")).get(b"user.test"),
            None
        );
        assert_eq!(
            get_user_xattrs(&target_dis.join("f.txt")).get(b"user.existing"),
            Some(b"untouched".as_slice())
        );

        // 4. XattrSyncPolicy serde round-trip verification.
        for policy in [
            XattrSyncPolicy::Disabled,
            XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly),
            XattrSyncPolicy::BestEffort(XattrNamespace::All),
            XattrSyncPolicy::Require(XattrNamespace::UserOnly),
            XattrSyncPolicy::Require(XattrNamespace::All),
        ] {
            let json = serde_json::to_string(&policy).unwrap();
            let decoded: XattrSyncPolicy = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, policy);
        }
    }

    /// Regression (Tier 1 #1a): Cross-linked donor hardlinks MUST refuse in-place xattr writes
    /// before touching the filesystem, for BOTH `Require` and `BestEffort`, leaving donor xattrs
    /// 100% untouched.
    #[test]
    fn cross_linked_donor_xattr_conform_refuses_without_mutating_donor() {
        for xattr_policy in [
            XattrSyncPolicy::Require(XattrNamespace::UserOnly),
            XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly),
        ] {
            let s = Scratch::new("xattr-cross-linked-donor");
            let donor = s.path("donor");
            let target = s.path("target");
            fs::create_dir(&donor).unwrap();
            fs::create_dir(&target).unwrap();

            // S/a (red), S/b (blue): identical bytes & mtime.
            write_file(donor.join("a"), b"identical-payload");
            write_file(donor.join("b"), b"identical-payload");
            set_fixed_mtime(&donor.join("a"));
            set_fixed_mtime(&donor.join("b"));
            set_xattr(&donor.join("a"), b"user.tag", b"red");
            set_xattr(&donor.join("b"), b"user.tag", b"blue");

            // T/a hardlinked to S/b, T/b hardlinked to S/a.
            fs::hard_link(donor.join("b"), target.join("a")).unwrap();
            fs::hard_link(donor.join("a"), target.join("b")).unwrap();

            let report = SyncStream::bind(
                ObserveAll::including_one_sided(),
                MirrorEffectPolicy::default().with_xattr_policy(xattr_policy),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target,
                    ScopeOptions::default().with_xattr_policy(xattr_policy),
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert!(
                matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
                "expected Refused failure for {xattr_policy:?}, got {:?}",
                report.lanes[0].outcome
            );
            let err = report.lanes[0]
                .primary_effect_error
                .as_ref()
                .expect("primary effect error");
            assert_eq!(
                err.kind,
                EffectErrorKind::Refused,
                "expected Refused, got {err:?}"
            );
            assert_eq!(err.stage, "conform_xattrs");
            assert_eq!(report.lanes[0].accounting.xattrs_conformed, 0);

            // Both donor files MUST remain 100% untouched!
            assert_eq!(
                get_user_xattrs(&donor.join("a")).get(b"user.tag"),
                Some(b"red".as_slice())
            );
            assert_eq!(
                get_user_xattrs(&donor.join("b")).get(b"user.tag"),
                Some(b"blue".as_slice())
            );
        }
    }

    /// Regression (Tier 1 #1b): Self-aliased target siblings (T/a & T/b hardlinked to one target
    /// inode distinct from donor) MUST refuse in-place xattr conformance rather than flipping T/a
    /// and overwriting it with T/b while falsely reporting `xattrs_conformed == 2`.
    #[test]
    fn self_aliased_target_xattr_conform_refuses_without_mutating_siblings() {
        let s = Scratch::new("xattr-self-aliased-target");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        write_file(donor.join("a"), b"same-content");
        write_file(donor.join("b"), b"same-content");
        set_fixed_mtime(&donor.join("a"));
        set_fixed_mtime(&donor.join("b"));
        set_xattr(&donor.join("a"), b"user.tag", b"red");
        set_xattr(&donor.join("b"), b"user.tag", b"blue");

        // T/a and T/b share a single target inode distinct from donor.
        write_file(target.join("a"), b"same-content");
        set_fixed_mtime(&target.join("a"));
        set_xattr(&target.join("a"), b"user.tag", b"orig");
        fs::hard_link(target.join("a"), target.join("b")).unwrap();

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions::default()
                    .with_xattr_policy(XattrSyncPolicy::Require(XattrNamespace::UserOnly)),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert!(matches!(
            report.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        let err = report.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary effect error");
        assert_eq!(err.kind, EffectErrorKind::Refused);
        assert_eq!(err.stage, "conform_xattrs");
        assert_eq!(report.lanes[0].accounting.xattrs_conformed, 0);

        // Shared target inode and donor files remain completely untouched.
        assert_eq!(
            get_user_xattrs(&target.join("a")).get(b"user.tag"),
            Some(b"orig".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target.join("b")).get(b"user.tag"),
            Some(b"orig".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&donor.join("a")).get(b"user.tag"),
            Some(b"red".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&donor.join("b")).get(b"user.tag"),
            Some(b"blue".as_slice())
        );
    }

    /// Regression (Tier 1 #2): Selecting only `cache/` under an existing workspace root MUST NOT
    /// wipe or mutate the target workspace root's own xattrs by default (`conform_existing_root_xattrs: false`),
    /// while explicitly opting in via `.with_conform_existing_root_xattrs(true)` conforms the existing root.
    #[test]
    fn unselected_existing_workspace_root_xattrs_preserved_by_default_and_conformed_on_opt_in() {
        struct SelectCacheOnlyObs;
        impl ObservationPolicy for SelectCacheOnlyObs {
            type Context = ();

            fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
                Ok(RootAdmission::Enter {
                    context: (),
                    sides: Sides::BOTH,
                })
            }

            fn names(
                &self,
                _ctx: &(),
                parent: &Path,
                name: &OsStr,
                _presence: SidePresence,
                _early: EarlyHints,
            ) -> NameAdmission {
                if parent.as_os_str().is_empty() && name != OsStr::new("cache") {
                    NameAdmission::Prune
                } else {
                    NameAdmission::Observe
                }
            }

            fn shape(
                &self,
                _ctx: &(),
                _input: ShapeInput<'_>,
            ) -> Result<ShapeDecision<()>, PolicyError> {
                Ok(ShapeDecision::compare(
                    ComparisonRecipe::stat_key(),
                    SideDemands {
                        source: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                        target: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                    },
                ))
            }
        }

        let s = Scratch::new("xattr-existing-root-opt-in");
        let donor = s.path("donor");
        let target_default = s.path("target_default");
        let target_opt_in = s.path("target_opt_in");
        fs::create_dir_all(donor.join("cache")).unwrap();
        fs::create_dir_all(target_default.join("cache")).unwrap();
        fs::create_dir_all(target_opt_in.join("cache")).unwrap();

        // Donor root untagged; target workspace roots tagged `user.review=keep`.
        set_xattr(&target_default, b"user.review", b"keep");
        set_xattr(&target_opt_in, b"user.review", b"keep");

        // `cache/item` present on both with identical bytes/mtime, donor tagged `user.review=from_donor`.
        write_file(donor.join("cache/item"), b"cached-bytes");
        write_file(target_default.join("cache/item"), b"cached-bytes");
        write_file(target_opt_in.join("cache/item"), b"cached-bytes");
        set_fixed_mtime(&donor.join("cache/item"));
        set_fixed_mtime(&target_default.join("cache/item"));
        set_fixed_mtime(&target_opt_in.join("cache/item"));
        set_xattr(&donor.join("cache/item"), b"user.review", b"from_donor");

        let xattr_policy = XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly);

        // 1. Default (`conform_existing_root_xattrs: false`): `cache/item` receives donor tag,
        //    target workspace root STILL keeps `user.review=keep`!
        let default_opts = ScopeOptions::default().with_xattr_policy(xattr_policy);
        assert!(!default_opts.conform_existing_root_xattrs);
        let rep_default = SyncStream::bind(
            SelectCacheOnlyObs,
            MirrorEffectPolicy::default().with_xattr_policy(xattr_policy),
            &donor,
            vec![StreamLaneSpec::writer(&target_default, default_opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(rep_default.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(rep_default.lanes[0].accounting.xattrs_conformed, 1);
        assert_eq!(
            get_user_xattrs(&target_default.join("cache/item")).get(b"user.review"),
            Some(b"from_donor".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target_default).get(b"user.review"),
            Some(b"keep".as_slice()),
            "existing workspace root xattr MUST remain untouched by default"
        );

        // 2. Explicit opt-in (`.with_conform_existing_root_xattrs(true)`): existing root IS conformed!
        let opt_in_opts = ScopeOptions::default()
            .with_xattr_policy(xattr_policy)
            .with_conform_existing_root_xattrs(true);
        let rep_opt_in = SyncStream::bind(
            SelectCacheOnlyObs,
            MirrorEffectPolicy::default().with_xattr_policy(xattr_policy),
            &donor,
            vec![StreamLaneSpec::writer(&target_opt_in, opt_in_opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(rep_opt_in.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(rep_opt_in.lanes[0].accounting.xattrs_conformed, 2);
        assert_eq!(
            get_user_xattrs(&target_opt_in.join("cache/item")).get(b"user.review"),
            Some(b"from_donor".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target_opt_in).get(b"user.review"),
            None,
            "explicit conform_existing_root_xattrs(true) must conform existing root to untagged donor"
        );
    }

    /// Regression + control for prepared-metadata reuse in `apply_xattrs_in_place`:
    /// donor-aliased `nlink == 1` inodes (`donor == target` via `allow_overlapping_roots`) are
    /// refused before touching xattrs both when observation demanded attributes (`ObserveAll`) and
    /// when a custom policy compared without demanding attributes (exercising the `symlink_metadata`
    /// fallback).
    #[test]
    fn donor_aliased_xattr_conform_refuses_with_and_without_prepared_observation_metadata() {
        struct NoAttrDemandObs;
        impl ObservationPolicy for NoAttrDemandObs {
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
                _input: ShapeInput<'_>,
            ) -> Result<ShapeDecision<()>, PolicyError> {
                Ok(ShapeDecision::compare(
                    ComparisonRecipe::stat_key(),
                    SideDemands::default(),
                ))
            }
        }
        struct ForceConformXattrs;
        impl EffectPolicy<()> for ForceConformXattrs {
            fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
                for idx in 0..builder.len() {
                    let s = builder.entry_summary(idx);
                    if matches!(s.target_kind, Available::Present(Kind::File)) {
                        builder.conform_xattrs(idx, XattrNamespace::UserOnly)?;
                    } else {
                        builder.keep(idx)?;
                    }
                }
                Ok(())
            }
        }

        let s = Scratch::new("xattr-donor-alias-prepared-vs-fallback");
        let shared = s.path("shared");
        fs::create_dir(&shared).unwrap();
        write_file(shared.join("f.txt"), b"same-inode");
        set_xattr(&shared.join("f.txt"), b"user.tag", b"keep-me");
        assert_eq!(
            fs::symlink_metadata(shared.join("f.txt")).unwrap().nlink(),
            1
        );

        let xattr_policy = XattrSyncPolicy::Require(XattrNamespace::UserOnly);
        let opts = ScopeOptions::default().with_xattr_policy(xattr_policy);

        // 1. Prepared donor & target metadata (`ObserveAll::paired_only()`): refused with zero extra stats.
        let rep_prepared = SyncStream::bind(
            ObserveAll::paired_only(),
            ForceConformXattrs,
            &shared,
            vec![StreamLaneSpec::writer(&shared, opts.clone())],
            SyncStreamConfig::default().with_allow_overlapping_roots(true),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert!(matches!(
            rep_prepared.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        let err_prep = rep_prepared.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary error");
        assert_eq!(err_prep.kind, EffectErrorKind::Refused);
        assert_eq!(err_prep.stage, "conform_xattrs");
        assert_eq!(rep_prepared.lanes[0].accounting.xattrs_conformed, 0);
        assert_eq!(
            get_user_xattrs(&shared.join("f.txt")).get(b"user.tag"),
            Some(b"keep-me".as_slice())
        );

        // 2. Unprepared observation attributes (`SideDemands::default()`): fallback stat still refuses!
        let rep_fallback = SyncStream::bind(
            NoAttrDemandObs,
            ForceConformXattrs,
            &shared,
            vec![StreamLaneSpec::writer(&shared, opts.clone())],
            SyncStreamConfig::default().with_allow_overlapping_roots(true),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert!(matches!(
            rep_fallback.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        let err_fb = rep_fallback.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary error");
        assert_eq!(err_fb.kind, EffectErrorKind::Refused);
        assert_eq!(err_fb.stage, "conform_xattrs");
        assert_eq!(rep_fallback.lanes[0].accounting.xattrs_conformed, 0);
        assert_eq!(
            get_user_xattrs(&shared.join("f.txt")).get(b"user.tag"),
            Some(b"keep-me".as_slice())
        );

        // 3. Positive control: independent target file under `NoAttrDemandObs` conforms xattrs cleanly.
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();
        write_file(donor.join("f.txt"), b"indep");
        write_file(target.join("f.txt"), b"indep");
        set_xattr(&donor.join("f.txt"), b"user.tag", b"new-tag");
        set_xattr(&target.join("f.txt"), b"user.tag", b"old-tag");
        let rep_ctrl = SyncStream::bind(
            NoAttrDemandObs,
            ForceConformXattrs,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(rep_ctrl.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(rep_ctrl.lanes[0].accounting.xattrs_conformed, 1);
        assert_eq!(
            get_user_xattrs(&target.join("f.txt")).get(b"user.tag"),
            Some(b"new-tag".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&donor.join("f.txt")).get(b"user.tag"),
            Some(b"new-tag".as_slice())
        );
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RouteSearchCtx {
        Search,
        SelectedMirror,
    }

    /// Custom `**/cache`-style observation policy with NO manifest `DeclaredRole::RouteOnly`
    /// markers and `Demand::NONE` on routing ancestors so we can assert ZERO attribute and
    /// ZERO xattr acquisition on routes.
    struct CacheSearchObs;
    impl ObservationPolicy for CacheSearchObs {
        type Context = RouteSearchCtx;

        fn bind_root(
            &self,
            _root: RootBinding<'_>,
        ) -> Result<RootAdmission<Self::Context>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: RouteSearchCtx::Search,
                sides: Sides::BOTH,
            })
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
            let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
            match *ctx {
                RouteSearchCtx::Search => {
                    if !src_dir {
                        return Ok(ShapeDecision::omit());
                    }
                    let next_ctx = if input.name == "cache" {
                        RouteSearchCtx::SelectedMirror
                    } else {
                        RouteSearchCtx::Search
                    };
                    // Zero attribute demands on search routes!
                    Ok(ShapeDecision::compare(
                        ComparisonRecipe::stat_key(),
                        SideDemands {
                            source: Demand::NONE,
                            target: Demand::NONE,
                        },
                    )
                    .with_descent(
                        Sides {
                            source: true,
                            target: tgt_dir,
                        },
                        next_ctx,
                    ))
                }
                RouteSearchCtx::SelectedMirror => {
                    let src_present = matches!(
                        input.source_kind,
                        SourceObservation::Observed(Available::Present(_))
                    );
                    let tgt_present = matches!(input.target_kind, Available::Present(_));
                    let mut decision = ShapeDecision::compare(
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
                        decision = decision.with_descent(
                            Sides {
                                source: src_dir,
                                target: tgt_dir,
                            },
                            RouteSearchCtx::SelectedMirror,
                        );
                    }
                    Ok(decision)
                }
            }
        }
    }

    struct CacheSearchEffect {
        xattr_policy: XattrSyncPolicy,
        manage_lazy_ancestors: bool,
    }

    impl EffectPolicy<RouteSearchCtx> for CacheSearchEffect {
        fn select(
            &self,
            builder: &mut SelectionBuilder<'_, RouteSearchCtx>,
        ) -> Result<(), EffectError> {
            let effective_xattr = if self.xattr_policy.is_enabled() {
                self.xattr_policy
            } else {
                builder.xattr_policy()
            };
            if effective_xattr.is_enabled() {
                builder.set_xattr_policy(effective_xattr);
            }
            let ctx = *builder.context();
            for idx in 0..builder.len() {
                let s = builder.entry_summary(idx);
                if s.omitted {
                    continue;
                }
                match ctx {
                    RouteSearchCtx::Search => {
                        let descent = builder
                            .default_descent(idx)
                            .cloned()
                            .expect("search descent");
                        match descent.context {
                            RouteSearchCtx::Search => match s.target_kind {
                                Available::Present(Kind::Directory) => {
                                    builder.traverse_dir(idx, RouteSearchCtx::Search)?;
                                }
                                Available::Absent => {
                                    if self.manage_lazy_ancestors {
                                        builder.create_if_needed(idx, RouteSearchCtx::Search)?;
                                    } else {
                                        builder
                                            .create_route_if_needed(idx, RouteSearchCtx::Search)?;
                                    }
                                }
                                _ => builder.keep(idx)?,
                            },
                            RouteSearchCtx::SelectedMirror => match s.target_kind {
                                Available::Present(Kind::Directory) => {
                                    builder.keep_dir(idx, RouteSearchCtx::SelectedMirror, None)?;
                                }
                                Available::Absent => {
                                    builder.create_dir(
                                        idx,
                                        CreateMode::VisibleDirect,
                                        RouteSearchCtx::SelectedMirror,
                                    )?;
                                }
                                _ => builder.expand(idx, RouteSearchCtx::SelectedMirror)?,
                            },
                        }
                    }
                    RouteSearchCtx::SelectedMirror => match (s.source_kind, s.target_kind) {
                        (
                            SourceObservation::Observed(Available::Present(Kind::File)),
                            Available::Absent,
                        ) => {
                            builder.create_leaf(idx)?;
                        }
                        (
                            SourceObservation::Observed(Available::Present(Kind::File)),
                            Available::Present(Kind::File),
                        ) => {
                            if s.comparison == Comparison::Equal {
                                if let Some(ns) = effective_xattr.namespace() {
                                    let d = builder.enrich_donor_xattrs(idx, ns)?;
                                    let t = builder.enrich_target_xattrs(idx, ns)?;
                                    if matches!((d.as_deref(), t.as_deref()), (Some(d), Some(t)) if xattrs_equal(d, t) == Some(false))
                                    {
                                        builder.conform_xattrs(idx, ns)?;
                                    } else {
                                        builder.keep(idx)?;
                                    }
                                } else {
                                    builder.keep(idx)?;
                                }
                            } else {
                                builder.replace_leaf(idx, ReplaceMode::DirectReplace)?;
                            }
                        }
                        (
                            SourceObservation::Observed(Available::Present(Kind::Directory)),
                            Available::Absent,
                        ) => {
                            builder.create_dir(
                                idx,
                                CreateMode::VisibleDirect,
                                RouteSearchCtx::SelectedMirror,
                            )?;
                        }
                        (
                            SourceObservation::Observed(Available::Present(Kind::Directory)),
                            Available::Present(Kind::Directory),
                        ) => {
                            builder.keep_dir(idx, RouteSearchCtx::SelectedMirror, None)?;
                        }
                        (
                            SourceObservation::Observed(Available::Absent),
                            Available::Present(Kind::File | Kind::Symlink),
                        ) => {
                            builder.remove_leaf(idx)?;
                        }
                        (
                            SourceObservation::Observed(Available::Absent),
                            Available::Present(Kind::Directory),
                        ) => {
                            builder.remove_dir(idx, RouteSearchCtx::SelectedMirror)?;
                        }
                        _ => builder.keep(idx)?,
                    },
                }
            }
            Ok(())
        }
    }

    /// Wave 1B Witness & Controls (execution):
    /// - `traverse_dir` and `create_route_if_needed` incur ZERO attribute/xattr acquisitions on routes.
    /// - No match at all: existing `pkg/` keeps `user.review=keep`, missing `missing/` not created.
    /// - Existing route with match: `pkg/` keeps `user.review=keep`, selected `pkg/cache/` conforms tags.
    /// - Missing route with two selected children sharing `pkg/`: `pkg/` materialized ONCE, counted once,
    ///   without inheriting donor xattrs or read-only mode; unmatched sibling never created.
    /// - Managed `create_if_needed` positive control inherits donor mode + xattrs when materialized.
    /// - Existing-root opt-in (`conform_existing_root_xattrs: false` vs `true`) preserved alongside routes.
    #[test]
    fn route_traversal_preserves_unselected_ancestor_tags_and_acquires_zero_route_attributes() {
        for xattr_policy in [
            XattrSyncPolicy::Disabled,
            XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly),
            XattrSyncPolicy::Require(XattrNamespace::UserOnly),
        ] {
            // 1. NO MATCH AT ALL: existing `pkg/` tagged `user.review=keep`, missing `absent_pkg/`
            //    with donor xattr + `0o550` mode, no `**/cache` anywhere.
            let s = Scratch::new("w1b-route-no-match");
            let donor = s.path("donor");
            let target = s.path("target");
            fs::create_dir_all(donor.join("pkg/other")).unwrap();
            fs::create_dir_all(donor.join("absent_pkg/deep")).unwrap();
            fs::create_dir_all(target.join("pkg/other")).unwrap();
            set_xattr(&target, b"user.review", b"keep-root");
            set_xattr(&target.join("pkg"), b"user.review", b"keep");
            set_xattr(&donor.join("absent_pkg"), b"user.donor_route", b"ignore-me");
            set_mode(donor.join("absent_pkg"), 0o550);

            let rep = SyncStream::bind(
                CacheSearchObs,
                CacheSearchEffect {
                    xattr_policy,
                    manage_lazy_ancestors: false,
                },
                &donor,
                vec![StreamLaneSpec::writer(
                    &target,
                    ScopeOptions::default().with_xattr_policy(xattr_policy),
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            set_mode(donor.join("absent_pkg"), 0o755);

            assert_eq!(
                rep.lanes[0].outcome,
                LaneOutcome::Completed,
                "{xattr_policy:?}"
            );
            assert_eq!(
                rep.lanes[0].accounting.xattrs_conformed, 0,
                "{xattr_policy:?}"
            );
            assert_eq!(
                rep.lanes[0].accounting.lazy_ancestors_materialized, 0,
                "{xattr_policy:?}"
            );
            assert!(
                !target.join("absent_pkg").exists(),
                "unmatched missing route must not be created"
            );
            assert_eq!(
                get_user_xattrs(&target).get(b"user.review"),
                Some(b"keep-root".as_slice()),
                "existing root tag must survive"
            );
            assert_eq!(
                get_user_xattrs(&target.join("pkg")).get(b"user.review"),
                Some(b"keep".as_slice()),
                "existing unselected routing ancestor `pkg/` MUST keep its tag ({xattr_policy:?})"
            );
            // Compare against a pure read-only `Walker` baseline: `traverse_dir` and
            // `create_route_if_needed` MUST add ZERO attribute acquisitions beyond observation
            // (and strictly ZERO total metadata acquisitions under `native-dirent`!).
            let mut baseline_walker: Walker<CacheSearchObs, (), ()> =
                Walker::bind_roots(CacheSearchObs, &donor, vec![LaneSpec::new(&target)]).unwrap();
            while let Some(step) = baseline_walker.next_step().unwrap() {
                if let Step::Group(visit) = step {
                    visit.commit_default();
                }
            }
            let base_obs = baseline_walker.metrics().observation;
            assert_eq!(
                rep.metrics.observation.donor_metadata_acquisitions,
                base_obs.donor_metadata_acquisitions,
                "traverse_dir / create_route_if_needed must add zero donor metadata acquisitions ({xattr_policy:?})"
            );
            assert_eq!(
                rep.metrics.observation.target_metadata_acquisitions,
                base_obs.target_metadata_acquisitions,
                "traverse_dir / create_route_if_needed must add zero target metadata acquisitions ({xattr_policy:?})"
            );
            #[cfg(feature = "native-dirent")]
            {
                assert_eq!(
                    rep.metrics.observation.donor_metadata_acquisitions, 0,
                    "zero donor metadata acquisitions on unmatched routes under native-dirent ({xattr_policy:?})"
                );
                assert_eq!(
                    rep.metrics.observation.target_metadata_acquisitions, 0,
                    "zero target metadata acquisitions on unmatched routes under native-dirent ({xattr_policy:?})"
                );
            }
            assert_eq!(
                rep.metrics.observation.donor_xattr_acquisitions, 0,
                "zero donor xattr acquisitions on unmatched routes ({xattr_policy:?})"
            );
            assert_eq!(
                rep.metrics.observation.target_xattr_acquisitions, 0,
                "zero target xattr acquisitions on unmatched routes ({xattr_policy:?})"
            );

            // 2. EXISTING ROUTE WITH MATCH: `pkg/` tagged `user.review=keep`, `pkg/cache/` selected
            //    with real tag drift (`user.stale=old` -> `user.cache=fresh`).
            let s2 = Scratch::new("w1b-route-existing-match");
            let donor2 = s2.path("donor");
            let target2 = s2.path("target");
            fs::create_dir_all(donor2.join("pkg/cache")).unwrap();
            fs::create_dir_all(target2.join("pkg/cache")).unwrap();
            set_xattr(&target2, b"user.review", b"keep-root");
            set_xattr(&target2.join("pkg"), b"user.review", b"keep");
            set_xattr(&donor2.join("pkg/cache"), b"user.cache", b"fresh");
            set_xattr(&target2.join("pkg/cache"), b"user.stale", b"old");

            let rep2 = SyncStream::bind(
                CacheSearchObs,
                CacheSearchEffect {
                    xattr_policy,
                    manage_lazy_ancestors: false,
                },
                &donor2,
                vec![StreamLaneSpec::writer(
                    &target2,
                    ScopeOptions::default().with_xattr_policy(xattr_policy),
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert_eq!(
                rep2.lanes[0].outcome,
                LaneOutcome::Completed,
                "{xattr_policy:?}"
            );
            assert_eq!(
                get_user_xattrs(&target2).get(b"user.review"),
                Some(b"keep-root".as_slice())
            );
            assert_eq!(
                get_user_xattrs(&target2.join("pkg")).get(b"user.review"),
                Some(b"keep".as_slice()),
                "existing routing ancestor `pkg/` MUST keep its tag when `pkg/cache/` matches ({xattr_policy:?})"
            );
            if xattr_policy.is_enabled() {
                assert_eq!(rep2.lanes[0].accounting.xattrs_conformed, 1);
                assert_eq!(
                    get_user_xattrs(&target2.join("pkg/cache")).get(b"user.cache"),
                    Some(b"fresh".as_slice())
                );
                assert_eq!(
                    get_user_xattrs(&target2.join("pkg/cache")).get(b"user.stale"),
                    None
                );
                // ONLY `pkg/cache` incurred xattr reads (1 donor, 1 target); ZERO on `pkg/`!
                assert_eq!(rep2.metrics.observation.donor_xattr_acquisitions, 1);
                assert_eq!(rep2.metrics.observation.target_xattr_acquisitions, 1);
            } else {
                assert_eq!(rep2.lanes[0].accounting.xattrs_conformed, 0);
                assert_eq!(
                    get_user_xattrs(&target2.join("pkg/cache")).get(b"user.stale"),
                    Some(b"old".as_slice())
                );
                assert_eq!(rep2.metrics.observation.donor_xattr_acquisitions, 0);
                assert_eq!(rep2.metrics.observation.target_xattr_acquisitions, 0);
            }

            // 3. MISSING ROUTE WITH TWO SELECTED CHILDREN SHARING MISSING PARENT `pkg/`:
            //    `pkg/` is materialized ONCE, counted once, has NO donor xattr copied, and is NOT
            //    forced to donor's `0o550`; `pkg/empty/` is never created.
            let s3 = Scratch::new("w1b-route-missing-shared");
            let donor3 = s3.path("donor");
            let target3 = s3.path("target");
            fs::create_dir_all(donor3.join("pkg/a/cache")).unwrap();
            fs::create_dir_all(donor3.join("pkg/b/cache")).unwrap();
            fs::create_dir_all(donor3.join("pkg/empty")).unwrap();
            write_file(donor3.join("pkg/a/cache/one.txt"), b"one");
            write_file(donor3.join("pkg/b/cache/two.txt"), b"two");
            write_file(donor3.join("pkg/empty/ignored.txt"), b"ignored");
            fs::create_dir_all(&target3).unwrap();
            set_xattr(&donor3.join("pkg"), b"user.donor_route", b"must-not-copy");
            set_xattr(&donor3.join("pkg/a/cache"), b"user.cache", b"a");
            set_xattr(&donor3.join("pkg/b/cache"), b"user.cache", b"b");
            set_mode(donor3.join("pkg"), 0o550);

            let rep3 = SyncStream::bind(
                CacheSearchObs,
                CacheSearchEffect {
                    xattr_policy,
                    manage_lazy_ancestors: false,
                },
                &donor3,
                vec![StreamLaneSpec::writer(
                    &target3,
                    ScopeOptions::default().with_xattr_policy(xattr_policy),
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            set_mode(donor3.join("pkg"), 0o755);

            let lane3 = &rep3.lanes[0];
            assert_eq!(lane3.outcome, LaneOutcome::Completed, "{xattr_policy:?}");
            assert!(
                !target3.join("pkg/empty").exists(),
                "unmatched sibling route must not be created"
            );
            assert_eq!(
                lane3
                    .materialized_lazy_ancestors
                    .iter()
                    .filter(|p| p.as_path() == Path::new("pkg"))
                    .count(),
                1,
                "shared missing parent `pkg/` must be counted exactly once"
            );
            assert_eq!(lane3.accounting.lazy_ancestors_materialized, 3); // pkg, pkg/a, pkg/b
            assert_eq!(lane3.accounting.progress.directories_created, 5); // pkg, pkg/a, pkg/a/cache, pkg/b, pkg/b/cache
            assert_eq!(
                get_user_xattrs(&target3.join("pkg")).get(b"user.donor_route"),
                None,
                "route-only lazy parent must not inherit donor xattrs"
            );
            assert_ne!(
                get_mode(target3.join("pkg")),
                0o550,
                "route-only lazy parent must not inherit donor read-only mode"
            );
            if xattr_policy.is_enabled() {
                assert_eq!(
                    get_user_xattrs(&target3.join("pkg/a/cache")).get(b"user.cache"),
                    Some(b"a".as_slice())
                );
                assert_eq!(
                    get_user_xattrs(&target3.join("pkg/b/cache")).get(b"user.cache"),
                    Some(b"b".as_slice())
                );
                // Donor xattr acquisitions ONLY for selected `pkg/a/cache`, `one.txt`, `pkg/b/cache`, `two.txt` (4);
                // ZERO for `pkg`, `pkg/a`, `pkg/b`, `pkg/empty`!
                assert_eq!(rep3.metrics.observation.donor_xattr_acquisitions, 4);
            } else {
                assert_eq!(rep3.metrics.observation.donor_xattr_acquisitions, 0);
            }
        }

        // 4. POSITIVE CONTROL: Managed `create_if_needed` (not route-only) DOES inherit donor
        //    mode (`0o750`) and donor xattrs when materialized, while still creating nothing on no-match.
        let s4 = Scratch::new("w1b-managed-create-if-needed");
        let donor4 = s4.path("donor");
        let target4 = s4.path("target");
        fs::create_dir_all(donor4.join("hit/cache")).unwrap();
        fs::create_dir_all(donor4.join("miss/other")).unwrap();
        write_file(donor4.join("hit/cache/item.txt"), b"ok");
        fs::create_dir_all(&target4).unwrap();
        set_xattr(&donor4.join("hit"), b"user.managed", b"inherited");
        set_mode(donor4.join("hit"), 0o750);

        let policy_req = XattrSyncPolicy::Require(XattrNamespace::UserOnly);
        let rep4 = SyncStream::bind(
            CacheSearchObs,
            CacheSearchEffect {
                xattr_policy: policy_req,
                manage_lazy_ancestors: true,
            },
            &donor4,
            vec![StreamLaneSpec::writer(
                &target4,
                ScopeOptions::default().with_xattr_policy(policy_req),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(rep4.lanes[0].outcome, LaneOutcome::Completed);
        assert!(!target4.join("miss").exists());
        assert_eq!(get_mode(target4.join("hit")), 0o750);
        assert_eq!(
            get_user_xattrs(&target4.join("hit")).get(b"user.managed"),
            Some(b"inherited".as_slice())
        );

        // 5. EXISTING-ROOT OPT-IN PRESERVED ALONGSIDE NESTED ROUTE:
        //    When `conform_existing_root_xattrs(true)` is set, the existing root conforms to
        //    untagged donor and selected `pkg/cache/` conforms, while unselected `pkg/` STILL keeps
        //    `user.review=keep`!
        let s5 = Scratch::new("w1b-existing-root-opt-in-nested-route");
        let donor5 = s5.path("donor");
        let target5 = s5.path("target");
        fs::create_dir_all(donor5.join("pkg/cache")).unwrap();
        fs::create_dir_all(target5.join("pkg/cache")).unwrap();
        set_xattr(&target5, b"user.root", b"wipe-on-opt-in");
        set_xattr(&target5.join("pkg"), b"user.review", b"keep");
        set_xattr(&donor5.join("pkg/cache"), b"user.cache", b"fresh");

        let policy_be = XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly);
        let rep5 = SyncStream::bind(
            CacheSearchObs,
            CacheSearchEffect {
                xattr_policy: policy_be,
                manage_lazy_ancestors: false,
            },
            &donor5,
            vec![StreamLaneSpec::writer(
                &target5,
                ScopeOptions::default()
                    .with_xattr_policy(policy_be)
                    .with_conform_existing_root_xattrs(true),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(rep5.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(rep5.lanes[0].accounting.xattrs_conformed, 2);
        assert_eq!(get_user_xattrs(&target5).get(b"user.root"), None);
        assert_eq!(
            get_user_xattrs(&target5.join("pkg")).get(b"user.review"),
            Some(b"keep".as_slice()),
            "root opt-in must NOT strip nested unselected routing ancestor `pkg/`"
        );
        assert_eq!(
            get_user_xattrs(&target5.join("pkg/cache")).get(b"user.cache"),
            Some(b"fresh".as_slice())
        );
    }

    /// Wave 1B Preview Honesty Witness & Controls:
    /// - Route traversal (`traverse_dir` / `create_route_if_needed`) exposes `TraverseDir` /
    ///   `CreateRouteIfNeeded` in preview with ZERO xattr acquisitions and ZERO metadata writes.
    /// - Managed `keep_dir` exposes `conform_xattrs: Some(UserOnly)` in preview whenever donor
    ///   and target directory xattrs actually differ (and `None` when already equal or disabled),
    ///   matching live execution 1-for-1.
    /// - Managed `create_if_needed` exposes `copy_xattrs: Some(UserOnly)` when donor carries
    ///   xattrs and `None` when untagged or disabled.
    /// - `SelectionBuilder::preview_with_options` propagates `ScopeOptions`-side `XattrSyncPolicy`
    ///   faithfully when the `EffectPolicy` itself delegates to `builder.xattr_policy()`.
    #[test]
    fn preview_exposes_managed_dir_xattr_work_and_keeps_routes_zero_acquisition() {
        let run_preview = |donor: &Path,
                           target: &Path,
                           effect: &CacheSearchEffect,
                           builder_xattr: Option<XattrSyncPolicy>|
         -> (
            Vec<(PathBuf, PlannedAction)>,
            diff_dirs_tree_inspect::ObservationCountersSnapshot,
        ) {
            let mut walker: Walker<CacheSearchObs, (), ()> =
                Walker::bind_roots(CacheSearchObs, donor, vec![LaneSpec::new(target)]).unwrap();
            let mut planned = Vec::new();
            while let Some(step) = walker.next_step().unwrap() {
                if let Step::Group(mut visit) = step {
                    let preview = {
                        let lane = visit.lane_mut(0).unwrap();
                        match builder_xattr {
                            Some(xp) => {
                                SelectionBuilder::preview_with_options(lane, effect, xp, None)
                                    .unwrap()
                            }
                            None => SelectionBuilder::preview(lane, effect).unwrap(),
                        }
                    };
                    let obs = visit.lane(0).unwrap();
                    for (slot_idx, action) in &preview.ops {
                        planned.push((obs.entry(*slot_idx).rel.to_path_buf(), *action));
                    }
                    let child_descents = preview
                        .descents
                        .into_iter()
                        .map(|d| ChildChoice {
                            name: obs.entry(d.slot_idx).name.to_os_string(),
                            sides: d.sides,
                            context: d.context,
                            state: (),
                            acc: (),
                        })
                        .collect();
                    visit.commit(CommitPlan {
                        lanes: vec![LaneCommit {
                            lane: 0,
                            child_descents,
                            extra_pruned_children: 0,
                        }],
                    });
                }
            }
            (planned, walker.metrics().observation)
        };

        for xattr_policy in [
            XattrSyncPolicy::Disabled,
            XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly),
            XattrSyncPolicy::Require(XattrNamespace::UserOnly),
        ] {
            let s = Scratch::new("w1b-preview-honesty");
            let donor = s.path("donor");
            let target = s.path("target");
            // 1. Existing route `pkg/` (tagged on target, untagged on donor) with:
            //    - `pkg/drifted/cache/` (paired dir with real tag drift)
            //    - `pkg/clean/cache/` (paired dir with matching tags)
            //    - `pkg/nohit/other/` (unmatched route)
            // 2. Missing route `absent_tagged/` (tagged on donor, absent on target)
            // 3. Missing route `absent_plain/` (untagged on donor, absent on target)
            fs::create_dir_all(donor.join("pkg/drifted/cache")).unwrap();
            fs::create_dir_all(donor.join("pkg/clean/cache")).unwrap();
            fs::create_dir_all(donor.join("pkg/nohit/other")).unwrap();
            fs::create_dir_all(donor.join("absent_tagged/other")).unwrap();
            fs::create_dir_all(donor.join("absent_plain/other")).unwrap();

            fs::create_dir_all(target.join("pkg/drifted/cache")).unwrap();
            fs::create_dir_all(target.join("pkg/clean/cache")).unwrap();
            fs::create_dir_all(target.join("pkg/nohit/other")).unwrap();

            set_xattr(&target.join("pkg"), b"user.review", b"keep");
            set_xattr(&donor.join("pkg/drifted/cache"), b"user.cache", b"fresh");
            set_xattr(&target.join("pkg/drifted/cache"), b"user.stale", b"old");
            set_xattr(&donor.join("pkg/clean/cache"), b"user.cache", b"same");
            set_xattr(&target.join("pkg/clean/cache"), b"user.cache", b"same");
            set_xattr(&donor.join("absent_tagged"), b"user.donor_dir", b"tag");

            let route_effect = CacheSearchEffect {
                xattr_policy,
                manage_lazy_ancestors: false,
            };
            let (planned, preview_obs) = run_preview(&donor, &target, &route_effect, None);

            // Preview must be strictly read-only.
            assert_eq!(
                get_user_xattrs(&target.join("pkg")).get(b"user.review"),
                Some(b"keep".as_slice())
            );
            assert_eq!(
                get_user_xattrs(&target.join("pkg/drifted/cache")).get(b"user.stale"),
                Some(b"old".as_slice())
            );
            assert!(!target.join("absent_tagged").exists());

            // Routing ancestors always plan TraverseDir / CreateRouteIfNeeded with ZERO xattr reads on routes!
            assert!(planned.contains(&(PathBuf::from("pkg"), PlannedAction::TraverseDir)));
            assert!(planned.contains(&(PathBuf::from("pkg/drifted"), PlannedAction::TraverseDir)));
            assert!(planned.contains(&(PathBuf::from("pkg/clean"), PlannedAction::TraverseDir)));
            assert!(planned.contains(&(PathBuf::from("pkg/nohit"), PlannedAction::TraverseDir)));
            assert!(planned.contains(&(
                PathBuf::from("absent_tagged"),
                PlannedAction::CreateRouteIfNeeded
            )));
            assert!(planned.contains(&(
                PathBuf::from("absent_plain"),
                PlannedAction::CreateRouteIfNeeded
            )));

            let expected_conform = xattr_policy.namespace();
            assert!(
                planned.contains(&(
                    PathBuf::from("pkg/drifted/cache"),
                    PlannedAction::KeepDir {
                        desired_mode: None,
                        conform_xattrs: expected_conform,
                    }
                )),
                "drifted selected dir must expose conform_xattrs={expected_conform:?} in preview ({xattr_policy:?}): {planned:?}"
            );
            assert!(
                planned.contains(&(
                    PathBuf::from("pkg/clean/cache"),
                    PlannedAction::KeepDir {
                        desired_mode: None,
                        conform_xattrs: None,
                    }
                )),
                "equal selected dir must report conform_xattrs=None in preview ({xattr_policy:?}): {planned:?}"
            );

            if xattr_policy.is_enabled() {
                // ONLY the two selected `cache` dirs incurred xattr reads (2 donor, 2 target);
                // ZERO on `pkg`, `pkg/drifted`, `pkg/clean`, `pkg/nohit`, `absent_tagged`, `absent_plain`!
                assert_eq!(preview_obs.donor_xattr_acquisitions, 2, "{xattr_policy:?}");
                assert_eq!(preview_obs.target_xattr_acquisitions, 2, "{xattr_policy:?}");
            } else {
                assert_eq!(preview_obs.donor_xattr_acquisitions, 0);
                assert_eq!(preview_obs.target_xattr_acquisitions, 0);
            }

            // Managed `create_if_needed` preview exposes `copy_xattrs: Some(UserOnly)` on tagged donor
            // and `None` on untagged donor (or when disabled).
            let managed_effect = CacheSearchEffect {
                xattr_policy,
                manage_lazy_ancestors: true,
            };
            let (managed_planned, _) = run_preview(&donor, &target, &managed_effect, None);
            assert!(
                managed_planned.contains(&(
                    PathBuf::from("absent_tagged"),
                    PlannedAction::CreateIfNeeded {
                        copy_xattrs: expected_conform,
                    }
                )),
                "managed CreateIfNeeded must expose copy_xattrs={expected_conform:?}: {managed_planned:?}"
            );
            assert!(
                managed_planned.contains(&(
                    PathBuf::from("absent_plain"),
                    PlannedAction::CreateIfNeeded { copy_xattrs: None }
                )),
                "untagged managed CreateIfNeeded must report copy_xattrs=None: {managed_planned:?}"
            );

            // Live execution must match preview 1-for-1!
            let preview_conform_count = planned
                .iter()
                .filter(|(_, a)| {
                    matches!(
                        a,
                        PlannedAction::KeepDir {
                            conform_xattrs: Some(_),
                            ..
                        }
                    )
                })
                .count() as u64;
            let rep = SyncStream::bind(
                CacheSearchObs,
                route_effect,
                &donor,
                vec![StreamLaneSpec::writer(
                    &target,
                    ScopeOptions::default().with_xattr_policy(xattr_policy),
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert_eq!(rep.lanes[0].outcome, LaneOutcome::Completed);
            assert_eq!(
                rep.lanes[0].accounting.xattrs_conformed, preview_conform_count,
                "preview conform_xattrs count must equal live xattrs_conformed ({xattr_policy:?})"
            );
            assert_eq!(
                get_user_xattrs(&target.join("pkg")).get(b"user.review"),
                Some(b"keep".as_slice()),
                "unselected routing ancestor `pkg/` must preserve its tag"
            );
        }

        // Control: `SelectionBuilder::preview_with_options` exposes directory xattr conformance even
        // when `EffectPolicy` itself leaves `xattr_policy == Disabled` and delegates to `builder.xattr_policy()`.
        let s_opt = Scratch::new("w1b-preview-with-options");
        let donor_opt = s_opt.path("donor");
        let target_opt = s_opt.path("target");
        fs::create_dir_all(donor_opt.join("pkg/cache")).unwrap();
        fs::create_dir_all(target_opt.join("pkg/cache")).unwrap();
        set_xattr(&target_opt.join("pkg"), b"user.review", b"keep");
        set_xattr(&donor_opt.join("pkg/cache"), b"user.cache", b"new");
        set_xattr(&target_opt.join("pkg/cache"), b"user.cache", b"old");

        let delegating_effect = CacheSearchEffect {
            xattr_policy: XattrSyncPolicy::Disabled,
            manage_lazy_ancestors: false,
        };
        let (opt_planned, opt_obs) = run_preview(
            &donor_opt,
            &target_opt,
            &delegating_effect,
            Some(XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly)),
        );
        assert!(opt_planned.contains(&(PathBuf::from("pkg"), PlannedAction::TraverseDir)));
        assert!(opt_planned.contains(&(
            PathBuf::from("pkg/cache"),
            PlannedAction::KeepDir {
                desired_mode: None,
                conform_xattrs: Some(XattrNamespace::UserOnly),
            }
        )));
        assert_eq!(opt_obs.donor_xattr_acquisitions, 1);
        assert_eq!(opt_obs.target_xattr_acquisitions, 1);
    }
}

/// Regression (Tier 1 #1c): `SelectionBuilder::conform_metadata` MUST refuse in-place `chmod` on
/// multiply linked (`nlink > 1`) regular files before altering donor or sibling permissions.
#[cfg(unix)]
#[test]
fn conform_metadata_refuses_in_place_chmod_on_multiply_linked_regular_file() {
    struct ConformExecPolicy;
    impl EffectPolicy<()> for ConformExecPolicy {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let s = builder.entry_summary(idx);
                if matches!(s.target_kind, Available::Present(Kind::File)) {
                    builder.conform_metadata(idx, true)?;
                } else {
                    builder.keep(idx)?;
                }
            }
            Ok(())
        }
    }

    // Case 1: target file hardlinked to donor file (0o644) -> refused without chmodding donor!
    let s = Scratch::new("conform-metadata-hardlink-refusal");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();

    write_file(donor.join("script.sh"), b"#!/bin/sh\necho hi\n");
    set_mode(donor.join("script.sh"), 0o644);
    fs::hard_link(donor.join("script.sh"), target.join("script.sh")).unwrap();

    let rep_donor_alias = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformExecPolicy,
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(matches!(
        rep_donor_alias.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    let err = rep_donor_alias.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("primary effect error");
    assert_eq!(err.kind, EffectErrorKind::Refused);
    assert_eq!(err.stage, "conform_metadata");
    assert_eq!(
        rep_donor_alias.lanes[0].accounting.retained_permissions_set,
        0
    );
    assert_eq!(
        get_mode(donor.join("script.sh")),
        0o644,
        "donor permissions must stay untouched"
    );

    // Case 2: target file hardlinked to an external target sibling (0o644) -> refused without chmodding sibling!
    let target2 = s.path("target2");
    fs::create_dir(&target2).unwrap();
    write_file(target2.join("script.sh"), b"#!/bin/sh\necho hi\n");
    set_mode(target2.join("script.sh"), 0o644);
    let sibling_alias = s.path("external_alias.sh");
    fs::hard_link(target2.join("script.sh"), &sibling_alias).unwrap();

    let rep_sibling_alias = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformExecPolicy,
        &donor,
        vec![StreamLaneSpec::writer(&target2, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(matches!(
        rep_sibling_alias.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    let err2 = rep_sibling_alias.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("primary effect error");
    assert_eq!(err2.kind, EffectErrorKind::Refused);
    assert_eq!(err2.stage, "conform_metadata");
    assert_eq!(
        rep_sibling_alias.lanes[0]
            .accounting
            .retained_permissions_set,
        0
    );
    assert_eq!(
        get_mode(&sibling_alias),
        0o644,
        "hardlinked sibling permissions must stay untouched"
    );
    assert_eq!(
        get_mode(target2.join("script.sh")),
        0o644,
        "target permissions must stay untouched"
    );

    // Case 3: target file hardlinked to an unselected donor name (0o644) -> refused without chmodding!
    let target3 = s.path("target3");
    fs::create_dir(&target3).unwrap();
    write_file(donor.join("unselected.sh"), b"#!/bin/sh\necho hi\n");
    set_mode(donor.join("unselected.sh"), 0o644);
    set_mode(donor.join("script.sh"), 0o755);
    fs::hard_link(donor.join("unselected.sh"), target3.join("script.sh")).unwrap();

    let rep_unselected = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformExecPolicy,
        &donor,
        vec![StreamLaneSpec::writer(&target3, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        rep_unselected.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    let err3 = rep_unselected.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("primary effect error");
    assert_eq!(err3.kind, EffectErrorKind::Refused);
    assert_eq!(err3.stage, "conform_metadata");
    assert_eq!(
        rep_unselected.lanes[0].accounting.retained_permissions_set,
        0
    );
    assert_eq!(get_mode(donor.join("script.sh")), 0o755);
    assert_eq!(get_mode(donor.join("unselected.sh")), 0o644);
    assert_eq!(get_mode(target3.join("script.sh")), 0o644);

    // Case 4: target file hardlinked to an in-target sibling (0o644) -> refused without chmodding!
    let target4 = s.path("target4");
    fs::create_dir(&target4).unwrap();
    write_file(target4.join("sibling.sh"), b"#!/bin/sh\necho hi\n");
    set_mode(target4.join("sibling.sh"), 0o644);
    fs::hard_link(target4.join("sibling.sh"), target4.join("script.sh")).unwrap();

    let rep_in_target_sib = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformExecPolicy,
        &donor,
        vec![StreamLaneSpec::writer(&target4, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        rep_in_target_sib.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    let err4 = rep_in_target_sib.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("primary effect error");
    assert_eq!(err4.kind, EffectErrorKind::Refused);
    assert_eq!(err4.stage, "conform_metadata");
    assert_eq!(
        rep_in_target_sib.lanes[0]
            .accounting
            .retained_permissions_set,
        0
    );
    assert_eq!(get_mode(target4.join("script.sh")), 0o644);
    assert_eq!(get_mode(target4.join("sibling.sh")), 0o644);
}

/// Regression + controls for shared `kernel::conform_retained_executable` via `SyncStream`:
/// - No-op retained hardlinks (donor, sibling, outside, and `nlink == 1` same-inode donor alias)
///   succeed without permission writes.
/// - Independent mismatched files change only `0o111` once and preserve other mode bits/inode/mtime.
/// - `nlink == 1` donor-aliased inodes (`donor == target` via `allow_overlapping_roots`) are
///   refused before `chmod` when executable state differs.
/// - Earlier successful `conform_metadata` updates remain credited when a later aliased file fails.
#[cfg(unix)]
#[test]
fn conform_metadata_allows_noop_hardlinks_refuses_donor_alias_and_preserves_prefix_credit() {
    use std::os::unix::fs::MetadataExt;

    struct ConformBoolPolicy(bool);
    impl EffectPolicy<()> for ConformBoolPolicy {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let s = builder.entry_summary(idx);
                if matches!(s.target_kind, Available::Present(Kind::File)) {
                    builder.conform_metadata(idx, self.0)?;
                } else {
                    builder.keep(idx)?;
                }
            }
            Ok(())
        }
    }

    let s = Scratch::new("conform-metadata-noop-alias-prefix");

    // 1. No-op retained hardlinks succeed (both executable=true on 0o755/0o641 and executable=false on 0o644).
    let donor_noop = s.path("donor_noop");
    let target_noop = s.path("target_noop");
    fs::create_dir(&donor_noop).unwrap();
    fs::create_dir(&target_noop).unwrap();

    write_file(donor_noop.join("a_donor.sh"), b"#!/bin/sh\n");
    set_mode(donor_noop.join("a_donor.sh"), 0o755);
    fs::hard_link(
        donor_noop.join("a_donor.sh"),
        target_noop.join("a_donor.sh"),
    )
    .unwrap();

    write_file(donor_noop.join("b_part.sh"), b"#!/bin/sh\n");
    set_mode(donor_noop.join("b_part.sh"), 0o755);
    let outside_exec = s.path("outside_exec.sh");
    write_file(&outside_exec, b"#!/bin/sh\n");
    set_mode(&outside_exec, 0o641);
    fs::hard_link(&outside_exec, target_noop.join("b_part.sh")).unwrap();

    let rep_noop_true = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformBoolPolicy(true),
        &donor_noop,
        vec![StreamLaneSpec::writer(
            &target_noop,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(rep_noop_true.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        rep_noop_true.lanes[0].accounting.retained_permissions_set,
        0
    );
    assert_eq!(get_mode(donor_noop.join("a_donor.sh")), 0o755);
    assert_eq!(get_mode(target_noop.join("b_part.sh")), 0o641);
    assert_eq!(get_mode(&outside_exec), 0o641);

    let donor_plain = s.path("donor_plain");
    let target_plain = s.path("target_plain");
    fs::create_dir(&donor_plain).unwrap();
    fs::create_dir(&target_plain).unwrap();
    write_file(donor_plain.join("plain.txt"), b"data");
    set_mode(donor_plain.join("plain.txt"), 0o644);
    fs::hard_link(
        donor_plain.join("plain.txt"),
        target_plain.join("plain.txt"),
    )
    .unwrap();

    let rep_noop_false = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformBoolPolicy(false),
        &donor_plain,
        vec![StreamLaneSpec::writer(
            &target_plain,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(rep_noop_false.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        rep_noop_false.lanes[0].accounting.retained_permissions_set,
        0
    );
    assert_eq!(get_mode(donor_plain.join("plain.txt")), 0o644);

    // 2. Donor-aliased `nlink == 1` inode (`donor == target` with `allow_overlapping_roots`):
    //    matching executable state succeeds as a no-op; mismatched state is refused before chmod.
    let shared_dir = s.path("same_root");
    fs::create_dir(&shared_dir).unwrap();
    write_file(shared_dir.join("single.sh"), b"#!/bin/sh\n");
    set_mode(shared_dir.join("single.sh"), 0o644);
    assert_eq!(
        fs::symlink_metadata(shared_dir.join("single.sh"))
            .unwrap()
            .nlink(),
        1
    );

    let rep_same_noop = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformBoolPolicy(false),
        &shared_dir,
        vec![StreamLaneSpec::writer(&shared_dir, ScopeOptions::default())],
        SyncStreamConfig::default().with_allow_overlapping_roots(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(rep_same_noop.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        rep_same_noop.lanes[0].accounting.retained_permissions_set,
        0
    );
    assert_eq!(get_mode(shared_dir.join("single.sh")), 0o644);

    let rep_same_refused = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformBoolPolicy(true),
        &shared_dir,
        vec![StreamLaneSpec::writer(&shared_dir, ScopeOptions::default())],
        SyncStreamConfig::default().with_allow_overlapping_roots(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        rep_same_refused.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    let err_same = rep_same_refused.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("primary effect error");
    assert_eq!(err_same.kind, EffectErrorKind::Refused);
    assert_eq!(err_same.stage, "conform_metadata");
    assert_eq!(
        rep_same_refused.lanes[0]
            .accounting
            .retained_permissions_set,
        0
    );
    assert_eq!(get_mode(shared_dir.join("single.sh")), 0o644);

    // 3. Independent mismatched file changes only `0o111` once and preserves inode/mtime;
    //    earlier successful correction stays credited when a later linked file fails.
    let donor_pref = s.path("donor_prefix");
    let target_pref = s.path("target_prefix");
    fs::create_dir(&donor_pref).unwrap();
    fs::create_dir(&target_pref).unwrap();
    write_file(donor_pref.join("a_indep.sh"), b"indep");
    write_file(donor_pref.join("b_linked.sh"), b"linked");
    set_mode(donor_pref.join("a_indep.sh"), 0o755);
    set_mode(donor_pref.join("b_linked.sh"), 0o755);

    write_file(target_pref.join("a_indep.sh"), b"indep");
    set_mode(target_pref.join("a_indep.sh"), 0o2640);
    let indep_before = fs::symlink_metadata(target_pref.join("a_indep.sh")).unwrap();

    let outside_b = s.path("outside_b.sh");
    write_file(&outside_b, b"linked");
    set_mode(&outside_b, 0o644);
    fs::hard_link(&outside_b, target_pref.join("b_linked.sh")).unwrap();

    let rep_pref = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformBoolPolicy(true),
        &donor_pref,
        vec![StreamLaneSpec::writer(
            &target_pref,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        rep_pref.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    let err_pref = rep_pref.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("primary effect error");
    assert_eq!(err_pref.kind, EffectErrorKind::Refused);
    assert_eq!(err_pref.stage, "conform_metadata");
    assert_eq!(
        rep_pref.lanes[0].accounting.retained_permissions_set, 1,
        "earlier successful chmod on a_indep.sh must stay credited"
    );
    let indep_after = fs::symlink_metadata(target_pref.join("a_indep.sh")).unwrap();
    assert_eq!(indep_after.ino(), indep_before.ino());
    assert_eq!(
        indep_after.modified().unwrap(),
        indep_before.modified().unwrap()
    );
    assert_eq!(indep_after.mode() & 0o7777, 0o2751);
    assert_eq!(get_mode(target_pref.join("b_linked.sh")), 0o644);
    assert_eq!(get_mode(&outside_b), 0o644);

    // Second run on a clean independent-only target reports 0 permission writes (idempotent once).
    fs::remove_file(donor_pref.join("b_linked.sh")).unwrap();
    fs::remove_file(target_pref.join("b_linked.sh")).unwrap();
    let rep_second = SyncStream::bind(
        ObserveAll::paired_only(),
        ConformBoolPolicy(true),
        &donor_pref,
        vec![StreamLaneSpec::writer(
            &target_pref,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(rep_second.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(rep_second.lanes[0].accounting.retained_permissions_set, 0);
    assert_eq!(get_mode(target_pref.join("a_indep.sh")), 0o2751);

    // 4. Fallback control: when observation did not demand donor attributes
    //    (`SideDemands::default()`), `conform_metadata` still refuses a donor-aliased
    //    `nlink == 1` inode via the `donor_abs` fallback and still conforms an independent file cleanly.
    struct NoAttrDemandObs;
    impl ObservationPolicy for NoAttrDemandObs {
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
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            Ok(ShapeDecision::compare(
                ComparisonRecipe::stat_key(),
                SideDemands::default(),
            ))
        }
    }
    let rep_omit_refused = SyncStream::bind(
        NoAttrDemandObs,
        ConformBoolPolicy(true),
        &shared_dir,
        vec![StreamLaneSpec::writer(&shared_dir, ScopeOptions::default())],
        SyncStreamConfig::default().with_allow_overlapping_roots(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert!(matches!(
        rep_omit_refused.lanes[0].outcome,
        LaneOutcome::Failed { .. }
    ));
    let err_omit = rep_omit_refused.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("primary effect error");
    assert_eq!(err_omit.kind, EffectErrorKind::Refused);
    assert_eq!(err_omit.stage, "conform_metadata");
    assert_eq!(
        rep_omit_refused.lanes[0]
            .accounting
            .retained_permissions_set,
        0
    );
    assert_eq!(get_mode(shared_dir.join("single.sh")), 0o644);

    let donor_fb = s.path("donor_fb");
    let target_fb = s.path("target_fb");
    fs::create_dir(&donor_fb).unwrap();
    fs::create_dir(&target_fb).unwrap();
    write_file(donor_fb.join("run.sh"), b"#!/bin/sh\n");
    write_file(target_fb.join("run.sh"), b"#!/bin/sh\n");
    set_mode(donor_fb.join("run.sh"), 0o755);
    set_mode(target_fb.join("run.sh"), 0o640);
    let rep_omit_ok = SyncStream::bind(
        NoAttrDemandObs,
        ConformBoolPolicy(true),
        &donor_fb,
        vec![StreamLaneSpec::writer(&target_fb, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(rep_omit_ok.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(rep_omit_ok.lanes[0].accounting.retained_permissions_set, 1);
    assert_eq!(get_mode(target_fb.join("run.sh")), 0o751);
}

// ============================================================================
// Stage 3: Opt-In Pairwise Btrfs Extent-Sharing Evidence & Sharing Repair
// ============================================================================

#[test]
fn sharing_policy_default_disabled_and_serde_roundtrip() {
    use diff_dirs_transfer_sync::{SharingPolicy, UnknownSharingAction};

    assert_eq!(SharingPolicy::default(), SharingPolicy::Disabled);
    assert_eq!(UnknownSharingAction::default(), UnknownSharingAction::Keep);
    assert_eq!(
        MirrorEffectPolicy::default().sharing_policy,
        SharingPolicy::Disabled
    );

    for policy in [
        SharingPolicy::Disabled,
        SharingPolicy::EnsurePrivateInode,
        SharingPolicy::BestEffortShared {
            require_private_inode: false,
            on_unknown: UnknownSharingAction::Keep,
        },
        SharingPolicy::BestEffortShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Renew,
        },
        SharingPolicy::VerifyRepairedShared {
            require_private_inode: false,
            on_unknown: UnknownSharingAction::Keep,
        },
        SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Keep,
        },
        SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Renew,
        },
    ] {
        let json = serde_json::to_string(&policy).unwrap();
        let decoded: SharingPolicy = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, policy);
    }
}

#[cfg(all(unix, not(all(target_os = "linux", feature = "file-comparison"))))]
#[test]
fn sharing_probe_without_file_comparison_reports_backend_unavailable_with_inode_classification() {
    use diff_dirs_transfer_sync::{
        InodeRelation, PairSharing, SharingUnknownReason, SharingVerdict,
    };

    let s = Scratch::new("sharing-no-fc");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();

    write_file(donor.join("private.bin"), b"same-bytes");
    write_file(target.join("private.bin"), b"same-bytes");

    write_file(donor.join("hardlink.bin"), b"link-bytes");
    fs::hard_link(donor.join("hardlink.bin"), target.join("hardlink.bin")).unwrap();

    write_file(donor.join("multilink.bin"), b"mult-bytes");
    write_file(target.join("multilink.bin"), b"mult-bytes");
    fs::hard_link(target.join("multilink.bin"), s.path("external_alias.bin")).unwrap();

    let mut walker = Walker::bind_roots(
        ObserveAll::paired_only(),
        &donor,
        vec![LaneSpec::new(&target)],
    )
    .unwrap();
    let mut probed = std::collections::BTreeMap::new();
    while let Some(step) = walker.next_step().unwrap() {
        if let Step::Group(mut visit) = step {
            if visit.relative().as_os_str().is_empty() {
                let mut lane = visit.lane_mut(0).unwrap();
                for idx in 0..lane.len() {
                    let name = lane.entry(idx).name.to_string_lossy().into_owned();
                    let res = lane.probe_pair_sharing(idx).unwrap();
                    probed.insert(name, res);
                }
            }
            visit.commit_default();
        }
    }

    assert_eq!(
        probed.get("private.bin").copied().flatten(),
        Some(PairSharing {
            verdict: SharingVerdict::Unknown(SharingUnknownReason::BackendUnavailable),
            inode: InodeRelation::DistinctPrivateInode,
        })
    );
    assert_eq!(
        probed.get("hardlink.bin").copied().flatten(),
        Some(PairSharing {
            verdict: SharingVerdict::Unknown(SharingUnknownReason::BackendUnavailable),
            inode: InodeRelation::SameInode,
        })
    );
    assert_eq!(
        probed.get("multilink.bin").copied().flatten(),
        Some(PairSharing {
            verdict: SharingVerdict::Unknown(SharingUnknownReason::BackendUnavailable),
            inode: InodeRelation::DistinctMultiplyLinkedInode,
        })
    );
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
mod btrfs_sharing_tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};
    use std::os::unix::fs::MetadataExt;
    use std::time::{Duration, SystemTime};

    use diff_dirs_transfer_sync::{
        InodeRelation, PairSharing, SharingPolicy, SharingUnknownReason, SharingVerdict,
        UnknownSharingAction,
    };

    /// Deterministic incompressible byte buffer via SplitMix64 so Btrfs allocates real
    /// uncompressed extents even on mounts configured with `compress=zstd`.
    fn incompressible_bytes(len: usize, seed: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        let mut state = seed;
        while out.len() < len {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            let bytes = z.to_le_bytes();
            let take = (len - out.len()).min(8);
            out.extend_from_slice(&bytes[..take]);
        }
        out
    }

    fn set_fixed_mtime(path: &Path) {
        let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }

    fn probe_root_file(donor: &Path, target: &Path, name: &str) -> Option<PairSharing> {
        let mut walker = Walker::bind_roots(
            ObserveAll::paired_only(),
            donor,
            vec![LaneSpec::new(target)],
        )
        .unwrap();
        let mut result = None;
        while let Some(step) = walker.next_step().unwrap() {
            if let Step::Group(mut visit) = step {
                if visit.relative().as_os_str().is_empty() {
                    let mut lane = visit.lane_mut(0).unwrap();
                    for idx in 0..lane.len() {
                        if lane.entry(idx).name == OsStr::new(name) {
                            result = lane.probe_pair_sharing(idx).unwrap();
                            break;
                        }
                    }
                }
                visit.commit_default();
            }
        }
        result
    }

    #[test]
    fn live_btrfs_pairwise_sharing_probe_repair_privatization_and_idempotence() {
        let s = Scratch::new("btrfs-sharing-live");
        let donor = s.path("donor");
        let target_a = s.path("target_a");
        let target_b = s.path("target_b");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target_a).unwrap();
        fs::create_dir(&target_b).unwrap();

        let payload = incompressible_bytes(32 * 1024, 0x2026_1215_cafe_babe);
        let tiny_payload = b"small-inline-btrfs-extent-fixture-64-bytes-exact-padding-0123456";
        assert_eq!(tiny_payload.len(), 64);

        // Donor files: 32 KiB incompressible data.bin, 64 B inline tiny.bin, 0 B empty.bin, 16 KiB sparse.bin
        write_file(donor.join("data.bin"), &payload);
        write_file(donor.join("tiny.bin"), tiny_payload);
        write_file(donor.join("empty.bin"), b"");
        {
            let f = fs::File::create(donor.join("sparse.bin")).unwrap();
            f.set_len(16 * 1024).unwrap();
        }
        for name in ["data.bin", "tiny.bin", "empty.bin", "sparse.bin"] {
            set_fixed_mtime(&donor.join(name));
        }

        // Target A: independent identical-bytes same-mtime copies of all files.
        write_file(target_a.join("data.bin"), &payload);
        write_file(target_a.join("tiny.bin"), tiny_payload);
        write_file(target_a.join("empty.bin"), b"");
        {
            let f = fs::File::create(target_a.join("sparse.bin")).unwrap();
            f.set_len(16 * 1024).unwrap();
        }
        for name in ["data.bin", "tiny.bin", "empty.bin", "sparse.bin"] {
            set_fixed_mtime(&target_a.join(name));
        }

        // Target B: hardlink to donor's data.bin (SameInode — NOT private!), independent copies of the rest.
        fs::hard_link(donor.join("data.bin"), target_b.join("data.bin")).unwrap();
        write_file(target_b.join("tiny.bin"), tiny_payload);
        write_file(target_b.join("empty.bin"), b"");
        {
            let f = fs::File::create(target_b.join("sparse.bin")).unwrap();
            f.set_len(16 * 1024).unwrap();
        }
        for name in ["tiny.bin", "empty.bin", "sparse.bin"] {
            set_fixed_mtime(&target_b.join(name));
        }

        // 0. Verify direct pairwise probes BEFORE any repair!
        let pre_a_data =
            probe_root_file(&donor, &target_a, "data.bin").expect("paired regular file");
        assert_eq!(
            pre_a_data,
            PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 0,
                    unshared_bytes: 32 * 1024,
                },
                inode: InodeRelation::DistinctPrivateInode,
            },
            "32 KiB incompressible independent copy on Btrfs must produce uncompressed NotFullyShared extents"
        );

        let pre_b_data =
            probe_root_file(&donor, &target_b, "data.bin").expect("paired regular file");
        assert_eq!(
            pre_b_data,
            PairSharing {
                verdict: SharingVerdict::FullyShared {
                    shared_bytes: 32 * 1024
                },
                inode: InodeRelation::SameInode,
            },
            "hardlink to donor must report SameInode alongside FullyShared"
        );

        let pre_a_empty =
            probe_root_file(&donor, &target_a, "empty.bin").expect("paired empty file");
        assert_eq!(
            pre_a_empty,
            PairSharing {
                verdict: SharingVerdict::VacuousEmpty,
                inode: InodeRelation::DistinctPrivateInode,
            }
        );

        let pre_a_sparse =
            probe_root_file(&donor, &target_a, "sparse.bin").expect("paired sparse file");
        assert_eq!(
            pre_a_sparse,
            PairSharing {
                verdict: SharingVerdict::VacuousSparseHoles,
                inode: InodeRelation::DistinctPrivateInode,
            }
        );

        let pre_a_tiny = probe_root_file(&donor, &target_a, "tiny.bin").expect("paired tiny file");
        assert_eq!(
            pre_a_tiny,
            PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::Inline),
                inode: InodeRelation::DistinctPrivateInode,
            },
            "64 B inline file on Btrfs must report Unknown(Inline)"
        );

        // Record inodes for files that must stay untouched.
        let donor_data_ino = fs::symlink_metadata(donor.join("data.bin")).unwrap().ino();
        let a_empty_ino = fs::symlink_metadata(target_a.join("empty.bin"))
            .unwrap()
            .ino();
        let a_tiny_ino = fs::symlink_metadata(target_a.join("tiny.bin"))
            .unwrap()
            .ino();
        let a_sparse_ino = fs::symlink_metadata(target_a.join("sparse.bin"))
            .unwrap()
            .ino();
        let b_empty_ino = fs::symlink_metadata(target_b.join("empty.bin"))
            .unwrap()
            .ino();
        let b_tiny_ino = fs::symlink_metadata(target_b.join("tiny.bin"))
            .unwrap()
            .ino();
        let b_sparse_ino = fs::symlink_metadata(target_b.join("sparse.bin"))
            .unwrap()
            .ino();

        // 1. Default SharingPolicy::Disabled MUST keep both A and B untouched (0 writes, 0 renewals)!
        let disabled_rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(&target_a, ScopeOptions::default()),
                StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
            ],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        for lane in &disabled_rep.lanes {
            assert_eq!(lane.outcome, LaneOutcome::Completed);
            assert_eq!(lane.accounting.renewed_owned, 0);
            assert_eq!(lane.accounting.policy.deviated, 0);
            assert_eq!(lane.accounting.progress.files_reflinked, 0);
            assert_eq!(lane.accounting.progress.files_copied, 0);
            assert_eq!(
                lane.accounting.sharing(),
                None,
                "disabled sharing must leave SharingAccounting None"
            );
        }
        assert_eq!(
            fs::symlink_metadata(target_b.join("data.bin"))
                .unwrap()
                .ino(),
            donor_data_ino
        );

        // 2. Verify SelectionBuilder::preview accurately projects repair_btrfs_sharing (A) and privatize_shared_inode (B)!
        let ensure_policy =
            MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            });
        {
            let mut preview_walker = Walker::bind_roots(
                ObserveAll::paired_only(),
                &donor,
                vec![LaneSpec::new(&target_a), LaneSpec::new(&target_b)],
            )
            .unwrap();
            let mut ops_a = Vec::new();
            let mut ops_b = Vec::new();
            while let Some(step) = preview_walker.next_step().unwrap() {
                if let Step::Group(mut visit) = step {
                    if visit.relative().as_os_str().is_empty() {
                        let prev_a =
                            SelectionBuilder::preview(visit.lane_mut(0).unwrap(), &ensure_policy)
                                .unwrap();
                        let obs_a = visit.lane(0).unwrap();
                        for (slot, action) in prev_a.ops {
                            ops_a.push((obs_a.entry(slot).rel.to_path_buf(), action));
                        }
                        let prev_b =
                            SelectionBuilder::preview(visit.lane_mut(1).unwrap(), &ensure_policy)
                                .unwrap();
                        let obs_b = visit.lane(1).unwrap();
                        for (slot, action) in prev_b.ops {
                            ops_b.push((obs_b.entry(slot).rel.to_path_buf(), action));
                        }
                    }
                    visit.commit_default();
                }
            }
            assert_eq!(
                ops_a,
                vec![(
                    PathBuf::from("data.bin"),
                    PlannedAction::RenewOwned {
                        mode: ReplaceMode::DirectReplace,
                        reason: "repair_btrfs_sharing",
                    }
                )]
            );
            assert_eq!(
                ops_b,
                vec![(
                    PathBuf::from("data.bin"),
                    PlannedAction::RenewOwned {
                        mode: ReplaceMode::DirectReplace,
                        reason: "privatize_shared_inode",
                    }
                )]
            );
        }

        // 3. Pass 1: VerifyRepairedShared { require_private_inode: true, on_unknown: Keep } with ReflinkRequired!
        let writer_opts = ScopeOptions {
            copy_policy: CopyPolicy::ReflinkRequired,
            ..ScopeOptions::default()
        };
        let pass1 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            ensure_policy,
            &donor,
            vec![
                StreamLaneSpec::writer(&target_a, writer_opts.clone()),
                StreamLaneSpec::writer(&target_b, writer_opts.clone()),
            ],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        for (tag, lane) in [("target_a", &pass1.lanes[0]), ("target_b", &pass1.lanes[1])] {
            assert_eq!(lane.outcome, LaneOutcome::Completed, "{tag}");
            assert_eq!(
                lane.accounting.renewed_owned, 1,
                "{tag}: expected 1 renewed_owned"
            );
            assert_eq!(
                lane.accounting.policy.deviated, 1,
                "{tag}: expected 1 policy.deviated"
            );
            assert_eq!(
                lane.accounting.progress.files_reflinked, 1,
                "{tag}: expected 1 FICLONE reflink"
            );
            assert_eq!(
                lane.accounting.progress.files_copied, 0,
                "{tag}: expected 0 byte copies"
            );
            let obs = lane.observed.as_ref().expect("observed summary collected");
            assert_eq!(
                obs.counts.files.changed, 0,
                "{tag}: Comparison::Equal MUST NOT be falsified"
            );
        }

        let s_a = pass1.lanes[0]
            .accounting
            .sharing()
            .expect("target_a sharing accounting");
        assert_eq!(s_a.observation_probes, 4);
        assert_eq!(s_a.observed_not_fully_shared_files, 1);
        assert_eq!(s_a.observed_not_fully_shared_shared_bytes, 0);
        assert_eq!(s_a.observed_not_fully_shared_unshared_bytes, 32 * 1024);
        assert_eq!(s_a.observed_vacuous_files, 2);
        assert_eq!(s_a.observed_vacuous_empty_files, 1);
        assert_eq!(s_a.observed_vacuous_sparse_files, 1);
        assert_eq!(s_a.observed_vacuous_sparse_bytes, 16 * 1024);
        assert_eq!(s_a.observed_unknown_files, 1);
        assert_eq!(s_a.observed_unknown_bytes, 64);
        assert_eq!(s_a.observed_unknown_by_reason.inline.files, 1);
        assert_eq!(s_a.observed_unknown_by_reason.inline.bytes, 64);
        assert_eq!(s_a.unknown_kept_files, 1);
        assert_eq!(s_a.observed_same_inode_files, 0);
        assert_eq!(s_a.privacy_renewals_attempted, 0);
        assert_eq!(s_a.sharing_renewals_attempted, 1);
        assert_eq!(s_a.sharing_renewals_installed, 1);

        let s_b = pass1.lanes[1]
            .accounting
            .sharing()
            .expect("target_b sharing accounting");
        assert_eq!(s_b.observation_probes, 4);
        assert_eq!(s_b.observed_fully_shared_files, 1);
        assert_eq!(s_b.observed_fully_shared_bytes, 32 * 1024);
        assert_eq!(s_b.observed_same_inode_files, 1);
        assert_eq!(s_b.privacy_renewals_attempted, 1);
        assert_eq!(s_b.privacy_renewals_installed, 1);
        assert_eq!(s_b.sharing_renewals_attempted, 0);
        assert_eq!(s_b.sharing_renewals_installed, 0);

        // Verify empty.bin, sparse.bin, tiny.bin were kept untouched on both A and B.
        assert_eq!(
            fs::symlink_metadata(target_a.join("empty.bin"))
                .unwrap()
                .ino(),
            a_empty_ino
        );
        assert_eq!(
            fs::symlink_metadata(target_a.join("tiny.bin"))
                .unwrap()
                .ino(),
            a_tiny_ino
        );
        assert_eq!(
            fs::symlink_metadata(target_a.join("sparse.bin"))
                .unwrap()
                .ino(),
            a_sparse_ino
        );
        assert_eq!(
            fs::symlink_metadata(target_b.join("empty.bin"))
                .unwrap()
                .ino(),
            b_empty_ino
        );
        assert_eq!(
            fs::symlink_metadata(target_b.join("tiny.bin"))
                .unwrap()
                .ino(),
            b_tiny_ino
        );
        assert_eq!(
            fs::symlink_metadata(target_b.join("sparse.bin"))
                .unwrap()
                .ino(),
            b_sparse_ino
        );

        // Verify Target B's data.bin is now a distinct private inode and donor's nlink dropped back to 1.
        assert_eq!(
            fs::symlink_metadata(donor.join("data.bin"))
                .unwrap()
                .nlink(),
            1
        );
        assert_ne!(
            fs::symlink_metadata(target_b.join("data.bin"))
                .unwrap()
                .ino(),
            donor_data_ino
        );
        assert_eq!(
            fs::symlink_metadata(target_b.join("data.bin"))
                .unwrap()
                .nlink(),
            1
        );
        assert_eq!(fs::read(target_a.join("data.bin")).unwrap(), payload);
        assert_eq!(fs::read(target_b.join("data.bin")).unwrap(), payload);

        // 4. Post-Pass-1 probes: BOTH A and B must now be FullyShared { 32768 } + DistinctPrivateInode!
        let post_a = probe_root_file(&donor, &target_a, "data.bin").unwrap();
        let post_b = probe_root_file(&donor, &target_b, "data.bin").unwrap();
        assert_eq!(
            post_a,
            PairSharing {
                verdict: SharingVerdict::FullyShared {
                    shared_bytes: 32 * 1024
                },
                inode: InodeRelation::DistinctPrivateInode,
            }
        );
        assert_eq!(post_b, post_a);

        // 5. Pass 2 (idempotence): exact same policy & roots -> 0 writes, 0 renewals, 0 deviations!
        let pass2 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            ensure_policy,
            &donor,
            vec![
                StreamLaneSpec::writer(&target_a, writer_opts.clone()),
                StreamLaneSpec::writer(&target_b, writer_opts.clone()),
            ],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        for (tag, lane) in [("target_a", &pass2.lanes[0]), ("target_b", &pass2.lanes[1])] {
            assert_eq!(lane.outcome, LaneOutcome::Completed, "{tag}");
            assert_eq!(
                lane.accounting.renewed_owned, 0,
                "{tag}: Pass 2 must be idempotent"
            );
            assert_eq!(
                lane.accounting.policy.deviated, 0,
                "{tag}: Pass 2 must have 0 deviations"
            );
            assert_eq!(
                lane.accounting.progress.files_reflinked, 0,
                "{tag}: Pass 2 must do 0 reflinks"
            );
            assert_eq!(
                lane.accounting.progress.files_copied, 0,
                "{tag}: Pass 2 must do 0 copies"
            );
        }

        // 6. Partial CoW overwrite on Target A (overwrite last 4 KiB with same bytes & same mtime)
        //    + DistinctMultiplyLinkedInode on Target B (external hardlink bumps st_nlink to 2)!
        {
            let mut f = fs::File::options()
                .write(true)
                .open(target_a.join("data.bin"))
                .unwrap();
            f.seek(SeekFrom::Start(28 * 1024)).unwrap();
            f.write_all(&payload[28 * 1024..]).unwrap();
            f.sync_data().unwrap();
            set_fixed_mtime(&target_a.join("data.bin"));
        }
        let external_alias = s.path("external_b_alias.bin");
        fs::hard_link(target_b.join("data.bin"), &external_alias).unwrap();

        let partial_a = probe_root_file(&donor, &target_a, "data.bin").unwrap();
        assert_eq!(
            partial_a,
            PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 28 * 1024,
                    unshared_bytes: 4 * 1024,
                },
                inode: InodeRelation::DistinctPrivateInode,
            },
            "partial CoW write must report exact shared/unshared split"
        );
        let mult_b = probe_root_file(&donor, &target_b, "data.bin").unwrap();
        assert_eq!(
            mult_b,
            PairSharing {
                verdict: SharingVerdict::FullyShared {
                    shared_bytes: 32 * 1024
                },
                inode: InodeRelation::DistinctMultiplyLinkedInode,
            },
            "externally hardlinked reflinked target must report DistinctMultiplyLinkedInode"
        );

        let pass3 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            ensure_policy,
            &donor,
            vec![
                StreamLaneSpec::writer(&target_a, writer_opts.clone()),
                StreamLaneSpec::writer(&target_b, writer_opts.clone()),
            ],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(pass3.lanes[0].accounting.renewed_owned, 1);
        assert_eq!(pass3.lanes[1].accounting.renewed_owned, 1);
        assert_eq!(
            probe_root_file(&donor, &target_a, "data.bin").unwrap(),
            PairSharing {
                verdict: SharingVerdict::FullyShared {
                    shared_bytes: 32 * 1024
                },
                inode: InodeRelation::DistinctPrivateInode,
            }
        );
        assert_eq!(
            probe_root_file(&donor, &target_b, "data.bin").unwrap(),
            PairSharing {
                verdict: SharingVerdict::FullyShared {
                    shared_bytes: 32 * 1024
                },
                inode: InodeRelation::DistinctPrivateInode,
            }
        );

        // 7. UnknownSharingAction::Renew under BestEffortShared renews inline tiny.bin without
        //    claiming verification, while strict VerifyRepairedShared fails honestly when tiny.bin stays Unknown(Inline).
        let best_effort_renew_unknown =
            MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::BestEffortShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Renew,
            });
        let pass4 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            best_effort_renew_unknown,
            &donor,
            vec![StreamLaneSpec::writer(
                &target_a,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkRequired,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(pass4.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(
            pass4.lanes[0].accounting.renewed_owned, 1,
            "BestEffortShared + Renew must renew only tiny.bin (data.bin/empty.bin/sparse.bin are settled)"
        );
        let s4 = pass4.lanes[0]
            .accounting
            .sharing()
            .expect("pass4 sharing accounting");
        assert_eq!(s4.sharing_renewals_attempted, 1);
        assert_eq!(s4.sharing_renewals_installed, 1);
        assert_eq!(s4.sharing_repairs_verified, 0);
        assert_eq!(s4.repair_verification_probes, 0);
        assert_ne!(
            fs::symlink_metadata(target_a.join("tiny.bin"))
                .unwrap()
                .ino(),
            a_tiny_ino
        );
    }

    /// Regression (Tier 1 #1d): Cross-linked donor files with `VerifyRepairedShared { require_private_inode: true }`,
    /// `CopyPolicy::ReflinkRequired`, and `XattrSyncPolicy::Require(UserOnly)` safely privatize both target
    /// entries (`renew_owned` -> private inodes with `nlink == 1`) and apply each donor's xattrs without
    /// mutating either donor file.
    #[test]
    fn ensure_shared_require_private_inode_safely_privatizes_cross_linked_donor_and_syncs_xattrs() {
        use diff_dirs_transfer_sync::{
            XattrNamespace, XattrObservation, XattrSet, XattrSyncPolicy,
        };
        use diff_dirs_tree_inspect::read_xattrs_nofollow;
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        fn set_xattr(path: &Path, name: &[u8], val: &[u8]) {
            let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
            let c_name = CString::new(name).unwrap();
            let rc = unsafe {
                libc::lsetxattr(
                    c_path.as_ptr(),
                    c_name.as_ptr(),
                    val.as_ptr().cast::<libc::c_void>(),
                    val.len(),
                    0,
                )
            };
            assert_eq!(
                rc,
                0,
                "lsetxattr({path:?}) failed: {}",
                std::io::Error::last_os_error()
            );
        }

        fn get_user_xattrs(path: &Path) -> XattrSet {
            match read_xattrs_nofollow(path, XattrNamespace::UserOnly).unwrap() {
                XattrObservation::Supported(set) => set,
                XattrObservation::Unsupported => panic!("expected Btrfs xattr support on {path:?}"),
            }
        }

        let s = Scratch::new("btrfs-privatize-cross-linked-xattrs");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        let payload = incompressible_bytes(32 * 1024, 0xfeed_face_2026_1222);
        write_file(donor.join("a"), &payload);
        write_file(donor.join("b"), &payload);
        set_fixed_mtime(&donor.join("a"));
        set_fixed_mtime(&donor.join("b"));
        set_xattr(&donor.join("a"), b"user.tag", b"red");
        set_xattr(&donor.join("b"), b"user.tag", b"blue");

        let donor_a_ino = fs::symlink_metadata(donor.join("a")).unwrap().ino();
        let donor_b_ino = fs::symlink_metadata(donor.join("b")).unwrap().ino();

        // Cross-link: T/a -> S/b, T/b -> S/a
        fs::hard_link(donor.join("b"), target.join("a")).unwrap();
        fs::hard_link(donor.join("a"), target.join("b")).unwrap();

        let xattr_policy = XattrSyncPolicy::Require(XattrNamespace::UserOnly);
        let sharing_policy = SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Keep,
        };
        let opts = ScopeOptions {
            copy_policy: CopyPolicy::ReflinkRequired,
            ..ScopeOptions::default()
        }
        .with_xattr_policy(xattr_policy);

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_sharing_policy(sharing_policy)
                .with_xattr_policy(xattr_policy),
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(report.lanes[0].accounting.renewed_owned, 2);
        assert_eq!(report.lanes[0].accounting.progress.files_reflinked, 2);
        assert_eq!(report.lanes[0].accounting.progress.files_copied, 0);

        let target_a_meta = fs::symlink_metadata(target.join("a")).unwrap();
        let target_b_meta = fs::symlink_metadata(target.join("b")).unwrap();
        assert_eq!(
            target_a_meta.nlink(),
            1,
            "T/a must be privatized (nlink == 1)"
        );
        assert_eq!(
            target_b_meta.nlink(),
            1,
            "T/b must be privatized (nlink == 1)"
        );
        assert_ne!(target_a_meta.ino(), donor_a_ino);
        assert_ne!(target_a_meta.ino(), donor_b_ino);
        assert_ne!(target_b_meta.ino(), donor_a_ino);
        assert_ne!(target_b_meta.ino(), donor_b_ino);
        assert_ne!(target_a_meta.ino(), target_b_meta.ino());

        // Target gets donor's respective xattrs; donors remain 100% untouched with nlink == 1!
        assert_eq!(
            get_user_xattrs(&target.join("a")).get(b"user.tag"),
            Some(b"red".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&target.join("b")).get(b"user.tag"),
            Some(b"blue".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&donor.join("a")).get(b"user.tag"),
            Some(b"red".as_slice())
        );
        assert_eq!(
            get_user_xattrs(&donor.join("b")).get(b"user.tag"),
            Some(b"blue".as_slice())
        );
        assert_eq!(fs::symlink_metadata(donor.join("a")).unwrap().nlink(), 1);
        assert_eq!(fs::symlink_metadata(donor.join("b")).unwrap().nlink(), 1);
    }

    /// Regression (Tier 1 #4): `SharingPolicy::VerifyRepairedShared` + `CopyPolicy::ReflinkRequired` on
    /// an independent equal copy ALONE (zero hardlinks in the fixture!) repairs via `FICLONE` on
    /// Pass 1, verifies `FullyShared` with 0 writes on Pass 2, and honors `UnknownSharingAction::{Keep, Renew}`
    /// specifically for inline `tiny.bin` (`Unknown(UnsupportedMapping)`).
    #[test]
    fn ensure_shared_repairs_independent_copy_alone_and_honors_on_unknown_for_inline_files() {
        let s = Scratch::new("btrfs-sharing-independent-only");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        let payload = incompressible_bytes(32 * 1024, 0x2026_1222_aaaa_bbbb);
        let tiny_payload = b"small-inline-btrfs-extent-fixture-64-bytes-exact-padding-0123456";
        assert_eq!(tiny_payload.len(), 64);

        write_file(donor.join("data.bin"), &payload);
        write_file(donor.join("tiny.bin"), tiny_payload);
        write_file(target.join("data.bin"), &payload);
        write_file(target.join("tiny.bin"), tiny_payload);
        for root in [&donor, &target] {
            set_fixed_mtime(&root.join("data.bin"));
            set_fixed_mtime(&root.join("tiny.bin"));
        }

        // Known negative BEFORE repair: zero hardlinks, independent unshared copy + inline unknown.
        assert_eq!(
            probe_root_file(&donor, &target, "data.bin").unwrap(),
            PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 0,
                    unshared_bytes: 32 * 1024,
                },
                inode: InodeRelation::DistinctPrivateInode,
            }
        );
        assert_eq!(
            probe_root_file(&donor, &target, "tiny.bin").unwrap(),
            PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::Inline),
                inode: InodeRelation::DistinctPrivateInode,
            }
        );

        let tiny_ino_before = fs::symlink_metadata(target.join("tiny.bin")).unwrap().ino();
        let writer_opts = ScopeOptions {
            copy_policy: CopyPolicy::ReflinkRequired,
            ..ScopeOptions::default()
        };

        // Pass 1: on_unknown = Keep -> repairs ONLY data.bin via FICLONE; tiny.bin untouched.
        let keep_policy =
            MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            });
        let pass1 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            keep_policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, writer_opts.clone())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(pass1.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(pass1.lanes[0].accounting.renewed_owned, 1);
        assert_eq!(pass1.lanes[0].accounting.progress.files_reflinked, 1);
        assert_eq!(pass1.lanes[0].accounting.progress.files_copied, 0);
        assert_eq!(
            fs::symlink_metadata(target.join("tiny.bin")).unwrap().ino(),
            tiny_ino_before
        );

        // Verified positive AFTER Pass 1.
        assert_eq!(
            probe_root_file(&donor, &target, "data.bin").unwrap(),
            PairSharing {
                verdict: SharingVerdict::FullyShared {
                    shared_bytes: 32 * 1024
                },
                inode: InodeRelation::DistinctPrivateInode,
            }
        );
        let data_ino_after_pass1 = fs::symlink_metadata(target.join("data.bin")).unwrap().ino();

        // Pass 2: idempotent -> 0 writes!
        let pass2 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            keep_policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, writer_opts.clone())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(pass2.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(pass2.lanes[0].accounting.renewed_owned, 0);
        assert_eq!(pass2.lanes[0].accounting.progress.files_reflinked, 0);
        assert_eq!(pass2.lanes[0].accounting.progress.files_copied, 0);

        // Pass 3a: BestEffortShared + on_unknown = Renew renews ONLY inline tiny.bin (0 verification probes).
        let renew_best_effort =
            MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::BestEffortShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Renew,
            });
        let pass3 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            renew_best_effort,
            &donor,
            vec![StreamLaneSpec::writer(&target, writer_opts.clone())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(pass3.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(pass3.lanes[0].accounting.renewed_owned, 1);
        let s3 = pass3.lanes[0]
            .accounting
            .sharing()
            .expect("pass3 sharing accounting");
        assert_eq!(s3.sharing_renewals_installed, 1);
        assert_eq!(s3.sharing_repairs_verified, 0);
        assert_eq!(s3.repair_verification_probes, 0);
        assert_ne!(
            fs::symlink_metadata(target.join("tiny.bin")).unwrap().ino(),
            tiny_ino_before
        );
        assert_eq!(
            fs::symlink_metadata(target.join("data.bin")).unwrap().ino(),
            data_ino_after_pass1
        );

        // Pass 3b: Strict VerifyRepairedShared + on_unknown = Renew re-probes tiny.bin and fails honestly
        // because inline data remains Unknown(Inline), reporting both the install and unmet verification.
        let renew_strict =
            MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Renew,
            });
        let pass3b = SyncStream::bind(
            ObserveAll::including_one_sided(),
            renew_strict,
            &donor,
            vec![StreamLaneSpec::writer(&target, writer_opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert!(matches!(
            pass3b.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        assert!(!pass3b.lanes[0].accounting.policy.satisfied);
        assert_eq!(pass3b.lanes[0].accounting.progress.files_reflinked, 1);
        let s3b = pass3b.lanes[0]
            .accounting
            .sharing()
            .expect("pass3b sharing accounting");
        assert_eq!(s3b.sharing_renewals_attempted, 1);
        assert_eq!(s3b.sharing_renewals_installed, 1);
        assert_eq!(s3b.sharing_repairs_verified, 0);
        assert_eq!(s3b.sharing_verification_unmet, 1);
        assert_eq!(s3b.repair_verification_probes, 1);
        assert_eq!(
            pass3b.lanes[0]
                .primary_effect_error
                .as_ref()
                .unwrap()
                .disposition,
            FailureDisposition::InstalledVerificationUnmet
        );
    }

    // ========================================================================
    // Wave 3 · 5-Row Standalone Sharing Fixture Matrix (BestEffort vs Ensure)
    // ========================================================================

    /// Row 1: Independent, equal, incompressible regular files across all 4
    /// `(BestEffortShared, VerifyRepairedShared) × (DirectReplace, AtomicStagedReplace)` modes.
    /// Establishes known negative first, runs repair, independently verifies `FullyShared`
    /// + `DistinctPrivateInode`, and confirms 0 repeat writes and 0 verification probes on Run 2.
    #[test]
    fn w3_row1_independent_equal_incompressible_best_effort_vs_strict_direct_and_staged() {
        use diff_dirs_transfer_sync::probe_pair_sharing_fresh;

        let payload = incompressible_bytes(32 * 1024, 0x2026_1222_1111_0001);
        for (label, sharing_policy, replace_mode, expect_verified) in [
            (
                "best_effort_direct",
                SharingPolicy::BestEffortShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                },
                ReplaceMode::DirectReplace,
                false,
            ),
            (
                "best_effort_staged",
                SharingPolicy::BestEffortShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                },
                ReplaceMode::AtomicStagedReplace,
                false,
            ),
            (
                "strict_direct",
                SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                },
                ReplaceMode::DirectReplace,
                true,
            ),
            (
                "strict_staged",
                SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                },
                ReplaceMode::AtomicStagedReplace,
                true,
            ),
        ] {
            let s = Scratch::new(&format!("w3-row1-{label}"));
            let donor = s.path("donor");
            let target = s.path("target");
            fs::create_dir(&donor).unwrap();
            fs::create_dir(&target).unwrap();
            write_file(donor.join("blob.bin"), &payload);
            write_file(target.join("blob.bin"), &payload);
            set_fixed_mtime(&donor.join("blob.bin"));
            set_fixed_mtime(&target.join("blob.bin"));

            // Known negative before repair.
            assert_eq!(
                probe_pair_sharing_fresh(&donor.join("blob.bin"), &target.join("blob.bin"))
                    .unwrap(),
                Some(PairSharing {
                    verdict: SharingVerdict::NotFullyShared {
                        shared_bytes: 0,
                        unshared_bytes: 32 * 1024,
                    },
                    inode: InodeRelation::DistinctPrivateInode,
                }),
                "{label}: pre-repair known negative"
            );

            let policy = MirrorEffectPolicy::default()
                .with_replace_mode(replace_mode)
                .with_sharing_policy(sharing_policy);
            let opts = ScopeOptions {
                copy_policy: CopyPolicy::ReflinkRequired,
                ..ScopeOptions::default()
            };

            // Run 1: repair.
            let run1 = SyncStream::bind(
                ObserveAll::including_one_sided(),
                policy,
                &donor,
                vec![StreamLaneSpec::writer(&target, opts.clone())],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert_eq!(run1.lanes[0].outcome, LaneOutcome::Completed, "{label}");
            assert!(run1.lanes[0].accounting.policy.satisfied, "{label}");
            assert_eq!(
                run1.lanes[0].accounting.progress.files_reflinked, 1,
                "{label}"
            );
            assert_eq!(run1.lanes[0].accounting.progress.files_copied, 0, "{label}");
            let sh1 = run1.lanes[0]
                .accounting
                .sharing()
                .expect("sharing accounting");
            assert_eq!(sh1.observation_probes, 1, "{label}");
            assert_eq!(sh1.observed_not_fully_shared_files, 1, "{label}");
            assert_eq!(sh1.observed_not_fully_shared_shared_bytes, 0, "{label}");
            assert_eq!(
                sh1.observed_not_fully_shared_unshared_bytes,
                32 * 1024,
                "{label}"
            );
            assert_eq!(sh1.privacy_renewals_attempted, 0, "{label}");
            assert_eq!(sh1.sharing_renewals_attempted, 1, "{label}");
            assert_eq!(sh1.sharing_renewals_installed, 1, "{label}");
            assert_eq!(
                sh1.sharing_repairs_verified,
                u64::from(expect_verified),
                "{label}"
            );
            assert_eq!(sh1.sharing_verification_unmet, 0, "{label}");
            assert_eq!(
                sh1.repair_verification_probes,
                u64::from(expect_verified),
                "{label}"
            );

            // Independent post-repair observation.
            assert_eq!(
                probe_pair_sharing_fresh(&donor.join("blob.bin"), &target.join("blob.bin"))
                    .unwrap(),
                Some(PairSharing {
                    verdict: SharingVerdict::FullyShared {
                        shared_bytes: 32 * 1024
                    },
                    inode: InodeRelation::DistinctPrivateInode,
                }),
                "{label}: independent post-repair verification"
            );
            assert_eq!(
                fs::read(target.join("blob.bin")).unwrap(),
                payload,
                "{label}"
            );
            let ino_after_run1 = fs::symlink_metadata(target.join("blob.bin")).unwrap().ino();

            // Run 2: 0 repeat writes AND 0 verification probes (already-settled pair is never re-probed!).
            let run2 = SyncStream::bind(
                ObserveAll::including_one_sided(),
                policy,
                &donor,
                vec![StreamLaneSpec::writer(&target, opts)],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert_eq!(
                run2.lanes[0].outcome,
                LaneOutcome::Completed,
                "{label} run2"
            );
            assert_eq!(run2.lanes[0].accounting.renewed_owned, 0, "{label} run2");
            assert_eq!(
                run2.lanes[0].accounting.progress.files_reflinked, 0,
                "{label} run2"
            );
            assert_eq!(
                fs::symlink_metadata(target.join("blob.bin")).unwrap().ino(),
                ino_after_run1,
                "{label} run2"
            );
            let sh2 = run2.lanes[0]
                .accounting
                .sharing()
                .expect("run2 sharing accounting");
            assert_eq!(sh2.observation_probes, 1, "{label} run2");
            assert_eq!(sh2.observed_fully_shared_files, 1, "{label} run2");
            assert_eq!(sh2.observed_fully_shared_bytes, 32 * 1024, "{label} run2");
            assert_eq!(sh2.sharing_renewals_attempted, 0, "{label} run2");
            assert_eq!(sh2.sharing_repairs_verified, 0, "{label} run2");
            assert_eq!(
                sh2.repair_verification_probes, 0,
                "{label} run2: settled pair must incur 0 verification probes"
            );
        }
    }

    /// Row 2: Same inode, cross-linked donor, and receiver with another outside name.
    /// Verifies donors and outside names stay untouched, private receivers are verified,
    /// xattrs/tags match each donor, final bytes are exact, and privacy counts stay distinct.
    #[test]
    fn w3_row2_same_inode_cross_linked_donor_and_outside_receiver_alias_with_xattrs() {
        use diff_dirs_transfer_sync::{
            XattrNamespace, XattrObservation, XattrSet, XattrSyncPolicy, probe_pair_sharing_fresh,
        };
        use diff_dirs_tree_inspect::read_xattrs_nofollow;
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        fn set_xattr(path: &Path, name: &[u8], val: &[u8]) {
            let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
            let c_name = CString::new(name).unwrap();
            let rc = unsafe {
                libc::lsetxattr(
                    c_path.as_ptr(),
                    c_name.as_ptr(),
                    val.as_ptr().cast::<libc::c_void>(),
                    val.len(),
                    0,
                )
            };
            assert_eq!(
                rc,
                0,
                "lsetxattr({path:?}) failed: {}",
                std::io::Error::last_os_error()
            );
        }

        fn get_user_xattrs(path: &Path) -> XattrSet {
            match read_xattrs_nofollow(path, XattrNamespace::UserOnly).unwrap() {
                XattrObservation::Supported(set) => set,
                XattrObservation::Unsupported => panic!("expected Btrfs xattr support on {path:?}"),
            }
        }

        let s = Scratch::new("w3-row2-privacy-aliases");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        let p_same = incompressible_bytes(32 * 1024, 0x2026_1222_2222_0001);
        let p_cross = incompressible_bytes(32 * 1024, 0x2026_1222_2222_0002);
        let p_ext = incompressible_bytes(32 * 1024, 0x2026_1222_2222_0003);

        write_file(donor.join("same.bin"), &p_same);
        write_file(donor.join("cross_a.bin"), &p_cross);
        write_file(donor.join("cross_b.bin"), &p_cross);
        write_file(donor.join("ext.bin"), &p_ext);
        for name in ["same.bin", "cross_a.bin", "cross_b.bin", "ext.bin"] {
            set_fixed_mtime(&donor.join(name));
        }
        set_xattr(&donor.join("same.bin"), b"user.role", b"donor-same");
        set_xattr(&donor.join("cross_a.bin"), b"user.role", b"donor-a");
        set_xattr(&donor.join("cross_b.bin"), b"user.role", b"donor-b");
        set_xattr(&donor.join("ext.bin"), b"user.role", b"donor-ext");

        // 1. Same inode with donor
        fs::hard_link(donor.join("same.bin"), target.join("same.bin")).unwrap();
        // 2. Cross-linked donor (T/cross_a -> S/cross_b, T/cross_b -> S/cross_a)
        fs::hard_link(donor.join("cross_b.bin"), target.join("cross_a.bin")).unwrap();
        fs::hard_link(donor.join("cross_a.bin"), target.join("cross_b.bin")).unwrap();
        // 3. Receiver with another outside name (independent copy, so BOTH unshared AND multiply-linked!)
        let outside_alias = s.path("outside_receiver_alias.bin");
        write_file(&outside_alias, &p_ext);
        set_fixed_mtime(&outside_alias);
        set_xattr(&outside_alias, b"user.role", b"outside-keep");
        fs::hard_link(&outside_alias, target.join("ext.bin")).unwrap();
        let outside_ino = fs::symlink_metadata(&outside_alias).unwrap().ino();

        // Pre-repair observations confirm each distinct relation.
        assert_eq!(
            probe_pair_sharing_fresh(&donor.join("same.bin"), &target.join("same.bin"))
                .unwrap()
                .unwrap()
                .inode,
            InodeRelation::SameInode
        );
        assert_eq!(
            probe_pair_sharing_fresh(&donor.join("ext.bin"), &target.join("ext.bin")).unwrap(),
            Some(PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 0,
                    unshared_bytes: 32 * 1024,
                },
                inode: InodeRelation::DistinctMultiplyLinkedInode,
            })
        );

        let xattr_policy = XattrSyncPolicy::Require(XattrNamespace::UserOnly);
        let sharing_policy = SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Keep,
        };
        let rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default()
                .with_replace_mode(ReplaceMode::AtomicStagedReplace)
                .with_xattr_policy(xattr_policy)
                .with_sharing_policy(sharing_policy),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkRequired,
                    ..ScopeOptions::default()
                }
                .with_xattr_policy(xattr_policy),
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(rep.lanes[0].outcome, LaneOutcome::Completed);
        let sh = rep.lanes[0]
            .accounting
            .sharing()
            .expect("row2 sharing accounting");
        assert_eq!(sh.observation_probes, 4);
        assert_eq!(sh.observed_same_inode_files, 1); // same.bin
        // cross_a, cross_b, and ext all have distinct inodes from their paired donor AND nlink == 2!
        assert_eq!(sh.observed_linked_target_files, 3);
        assert_eq!(sh.privacy_renewals_attempted, 4);
        assert_eq!(sh.privacy_renewals_installed, 4);
        // cross_a, cross_b, and ext were also NotFullyShared (cross_a/b pointed to sibling donor inode with distinct extents).
        assert_eq!(sh.sharing_renewals_attempted, 3);
        assert_eq!(sh.sharing_renewals_installed, 3);
        assert_eq!(sh.sharing_repairs_verified, 4);
        assert_eq!(sh.sharing_verification_unmet, 0);
        assert_eq!(sh.repair_verification_probes, 4);

        // Outside name untouched (inode, nlink == 1, tag, bytes).
        let out_meta = fs::symlink_metadata(&outside_alias).unwrap();
        assert_eq!(out_meta.ino(), outside_ino);
        assert_eq!(out_meta.nlink(), 1);
        assert_eq!(
            get_user_xattrs(&outside_alias).get(b"user.role"),
            Some(b"outside-keep".as_slice())
        );
        assert_eq!(fs::read(&outside_alias).unwrap(), p_ext);

        // Every receiver is private + FullyShared + exact bytes + matching donor xattr; every donor has nlink == 1.
        for (name, expected_bytes, expected_tag) in [
            ("same.bin", &p_same, b"donor-same".as_slice()),
            ("cross_a.bin", &p_cross, b"donor-a".as_slice()),
            ("cross_b.bin", &p_cross, b"donor-b".as_slice()),
            ("ext.bin", &p_ext, b"donor-ext".as_slice()),
        ] {
            assert_eq!(
                fs::symlink_metadata(donor.join(name)).unwrap().nlink(),
                1,
                "{name}"
            );
            assert_eq!(
                fs::symlink_metadata(target.join(name)).unwrap().nlink(),
                1,
                "{name}"
            );
            assert_eq!(
                get_user_xattrs(&donor.join(name)).get(b"user.role"),
                Some(expected_tag),
                "{name}"
            );
            assert_eq!(
                get_user_xattrs(&target.join(name)).get(b"user.role"),
                Some(expected_tag),
                "{name}"
            );
            assert_eq!(
                fs::read(target.join(name)).unwrap(),
                *expected_bytes,
                "{name}"
            );
            assert_eq!(
                probe_pair_sharing_fresh(&donor.join(name), &target.join(name)).unwrap(),
                Some(PairSharing {
                    verdict: SharingVerdict::FullyShared {
                        shared_bytes: 32 * 1024
                    },
                    inode: InodeRelation::DistinctPrivateInode,
                }),
                "{name}"
            );
        }
    }

    /// Row 3: Tiny inline and compressed data on host Btrfs (`compress=zstd:5`).
    /// Establishes actual verdicts (`Unknown(Inline)` and `Unknown(EncodedOrCompressed)`),
    /// tests `on_unknown: Keep` vs `Renew` across consecutive runs, discloses skipped unknowns
    /// and repeated best-effort writes, and proves strict staged (`PreRetirement`, 0 installs)
    /// vs strict direct (`InstalledVerificationUnmet`, install + unmet reported together).
    #[test]
    fn w3_row3_inline_and_compressed_unknowns_keep_vs_renew_and_best_effort_vs_strict() {
        use diff_dirs_transfer_sync::probe_pair_sharing_fresh;

        let s = Scratch::new("w3-row3-inline-compressed");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        let tiny = b"tiny-inline-file-for-btrfs-row3-fixture-64-bytes-exact-padding!!";
        assert_eq!(tiny.len(), 64);
        let compressible = "pub fn example_source_line() -> u64 { 0x1234_5678 }\n".repeat(640);
        assert!(compressible.len() > 16 * 1024);

        write_file(donor.join("a_inline.txt"), tiny);
        write_file(donor.join("b_compressed.rs"), compressible.as_bytes());
        write_file(target.join("a_inline.txt"), tiny);
        write_file(target.join("b_compressed.rs"), compressible.as_bytes());
        for root in [&donor, &target] {
            set_fixed_mtime(&root.join("a_inline.txt"));
            set_fixed_mtime(&root.join("b_compressed.rs"));
        }

        // Establish actual live Btrfs verdicts first.
        let inline_pair =
            probe_pair_sharing_fresh(&donor.join("a_inline.txt"), &target.join("a_inline.txt"))
                .unwrap()
                .unwrap();
        assert_eq!(
            inline_pair,
            PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::Inline),
                inode: InodeRelation::DistinctPrivateInode,
            }
        );
        let comp_pair = probe_pair_sharing_fresh(
            &donor.join("b_compressed.rs"),
            &target.join("b_compressed.rs"),
        )
        .unwrap()
        .unwrap();
        // On `compress=zstd:5` mounts this is Unknown(EncodedOrCompressed); assert exact verdict when encoded.
        let is_compressed =
            comp_pair.verdict == SharingVerdict::Unknown(SharingUnknownReason::EncodedOrCompressed);
        assert!(
            is_compressed || matches!(comp_pair.verdict, SharingVerdict::NotFullyShared { .. }),
            "unexpected verdict for compressible text file: {comp_pair:?}"
        );

        let opts = ScopeOptions {
            copy_policy: CopyPolicy::ReflinkRequired,
            ..ScopeOptions::default()
        };

        // 1. on_unknown = Keep across 2 consecutive runs: discloses skipped unknowns, 0 writes, 0 verification probes!
        let keep_strict =
            MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            });
        for run_idx in 1..=2 {
            let rep = SyncStream::bind(
                ObserveAll::including_one_sided(),
                keep_strict,
                &donor,
                vec![StreamLaneSpec::writer(&target, opts.clone())],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert_eq!(
                rep.lanes[0].outcome,
                LaneOutcome::Completed,
                "keep run {run_idx}"
            );
            let sh = rep.lanes[0]
                .accounting
                .sharing()
                .expect("keep sharing accounting");
            assert_eq!(
                sh.observed_unknown_by_reason.inline.files, 1,
                "keep run {run_idx}"
            );
            assert_eq!(
                sh.observed_unknown_by_reason.inline.bytes, 64,
                "keep run {run_idx}"
            );
            if is_compressed {
                assert_eq!(sh.observed_unknown_files, 2, "keep run {run_idx}");
                assert_eq!(
                    sh.observed_unknown_bytes,
                    64 + compressible.len() as u64,
                    "keep run {run_idx}"
                );
                assert_eq!(
                    sh.observed_unknown_by_reason.encoded_or_compressed.files, 1,
                    "keep run {run_idx}"
                );
                assert_eq!(
                    sh.observed_unknown_by_reason.encoded_or_compressed.bytes,
                    compressible.len() as u64,
                    "keep run {run_idx}"
                );
                assert_eq!(sh.unknown_kept_files, 2, "keep run {run_idx}");
                assert_eq!(
                    sh.unknown_kept_bytes,
                    64 + compressible.len() as u64,
                    "keep run {run_idx}"
                );
                assert_eq!(
                    rep.lanes[0].accounting.progress.files_reflinked, 0,
                    "keep run {run_idx}"
                );
                assert_eq!(sh.repair_verification_probes, 0, "keep run {run_idx}");
            }
        }

        // 2. BestEffortShared + on_unknown = Renew across 2 consecutive runs:
        //    succeeds without claiming verification, and REPEATS writes on Run 2 (disclosed!).
        let expected_unknown_count = if is_compressed { 2 } else { 1 };
        let renew_best_effort =
            MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::BestEffortShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Renew,
            });
        for run_idx in 1..=2 {
            let rep = SyncStream::bind(
                ObserveAll::including_one_sided(),
                renew_best_effort,
                &donor,
                vec![StreamLaneSpec::writer(&target, opts.clone())],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert_eq!(
                rep.lanes[0].outcome,
                LaneOutcome::Completed,
                "best-effort renew run {run_idx}"
            );
            let sh = rep.lanes[0]
                .accounting
                .sharing()
                .expect("best-effort renew accounting");
            assert_eq!(
                sh.sharing_renewals_attempted, expected_unknown_count,
                "run {run_idx}"
            );
            assert_eq!(
                sh.sharing_renewals_installed, expected_unknown_count,
                "run {run_idx}"
            );
            assert_eq!(sh.sharing_repairs_verified, 0, "run {run_idx}");
            assert_eq!(sh.repair_verification_probes, 0, "run {run_idx}");
            assert_eq!(
                rep.lanes[0].accounting.progress.files_reflinked, expected_unknown_count,
                "run {run_idx}"
            );
        }

        // 3. Strict VerifyRepairedShared + on_unknown = Renew under AtomicStagedReplace:
        //    probes staged sibling BEFORE rename -> unmet -> cleans up stage, preserves old inode/bytes,
        //    0 installs, FailureDisposition::PreRetirement!
        let inline_ino_before_staged = fs::symlink_metadata(target.join("a_inline.txt"))
            .unwrap()
            .ino();
        let strict_staged = MirrorEffectPolicy::default()
            .with_replace_mode(ReplaceMode::AtomicStagedReplace)
            .with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Renew,
            });
        let staged_rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            strict_staged,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts.clone())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert!(matches!(
            staged_rep.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        assert!(!staged_rep.lanes[0].accounting.policy.satisfied);
        assert_eq!(staged_rep.lanes[0].accounting.progress.files_reflinked, 0);
        assert_eq!(staged_rep.lanes[0].accounting.visible_completed, 0);
        let staged_err = staged_rep.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary error");
        assert_eq!(staged_err.stage, "verify_sharing");
        assert_eq!(staged_err.disposition, FailureDisposition::PreRetirement);
        let sh_staged = staged_rep.lanes[0]
            .accounting
            .sharing()
            .expect("staged sharing accounting");
        assert_eq!(sh_staged.sharing_renewals_attempted, 1);
        assert_eq!(sh_staged.sharing_renewals_installed, 0);
        assert_eq!(sh_staged.sharing_repairs_verified, 0);
        assert_eq!(sh_staged.sharing_verification_unmet, 1);
        assert_eq!(sh_staged.repair_verification_probes, 1);
        assert_eq!(
            fs::symlink_metadata(target.join("a_inline.txt"))
                .unwrap()
                .ino(),
            inline_ino_before_staged,
            "failed pre-rename verification must preserve old inode untouched"
        );
        let leftover_stages: Vec<_> = fs::read_dir(&target)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(".diff-dirs-leaf-")
            })
            .collect();
        assert!(
            leftover_stages.is_empty(),
            "staged sibling must be cleaned up: {leftover_stages:?}"
        );

        // 4. Strict VerifyRepairedShared + on_unknown = Renew under DirectReplace:
        //    installs file first, then fresh probe fails -> reports BOTH real install AND unmet verification!
        let strict_direct = MirrorEffectPolicy::default()
            .with_replace_mode(ReplaceMode::DirectReplace)
            .with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Renew,
            });
        let direct_rep = SyncStream::bind(
            ObserveAll::including_one_sided(),
            strict_direct,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert!(matches!(
            direct_rep.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        assert!(!direct_rep.lanes[0].accounting.policy.satisfied);
        assert_eq!(direct_rep.lanes[0].accounting.progress.files_reflinked, 1);
        assert_eq!(direct_rep.lanes[0].accounting.visible_completed, 1);
        let direct_err = direct_rep.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary error");
        assert_eq!(direct_err.stage, "verify_sharing");
        assert_eq!(
            direct_err.disposition,
            FailureDisposition::InstalledVerificationUnmet
        );
        let sh_direct = direct_rep.lanes[0]
            .accounting
            .sharing()
            .expect("direct sharing accounting");
        assert_eq!(sh_direct.sharing_renewals_attempted, 1);
        assert_eq!(sh_direct.sharing_renewals_installed, 1);
        assert_eq!(sh_direct.sharing_repairs_verified, 0);
        assert_eq!(sh_direct.sharing_verification_unmet, 1);
        assert_eq!(sh_direct.repair_verification_probes, 1);
        assert_ne!(
            fs::symlink_metadata(target.join("a_inline.txt"))
                .unwrap()
                .ino(),
            inline_ino_before_staged
        );
    }

    /// Row 4: Partial sharing, empty file (vacuous), and sparse holes (vacuous & mixed).
    /// Verifies exact logical byte accounting and keeps vacuous files strictly separate
    /// from shared data bytes.
    #[test]
    fn w3_row4_partial_sharing_empty_vacuous_and_sparse_holes_logical_bytes() {
        use diff_dirs_transfer_sync::probe_pair_sharing_fresh;

        let s = Scratch::new("w3-row4-partial-vacuous-sparse");
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        let payload32 = incompressible_bytes(32 * 1024, 0x2026_1222_4444_0001);
        let payload16 = incompressible_bytes(16 * 1024, 0x2026_1222_4444_0002);

        // 1. partial.bin: 32 KiB reflinked then last 4 KiB overwritten with identical bytes & mtime.
        write_file(donor.join("partial.bin"), &payload32);
        set_fixed_mtime(&donor.join("partial.bin"));
        reflink_copy::reflink(donor.join("partial.bin"), target.join("partial.bin")).unwrap();
        {
            let mut f = fs::File::options()
                .write(true)
                .open(target.join("partial.bin"))
                .unwrap();
            f.seek(SeekFrom::Start(28 * 1024)).unwrap();
            f.write_all(&payload32[28 * 1024..]).unwrap();
            f.sync_data().unwrap();
        }
        set_fixed_mtime(&target.join("partial.bin"));

        // 2. empty.bin: 0 B vacuous empty.
        write_file(donor.join("empty.bin"), b"");
        write_file(target.join("empty.bin"), b"");
        set_fixed_mtime(&donor.join("empty.bin"));
        set_fixed_mtime(&target.join("empty.bin"));

        // 3. sparse_all.bin: 64 KiB all-hole vacuous sparse.
        for root in [&donor, &target] {
            let f = fs::File::create(root.join("sparse_all.bin")).unwrap();
            f.set_len(64 * 1024).unwrap();
            set_fixed_mtime(&root.join("sparse_all.bin"));
        }

        // 4. sparse_mixed.bin: 16 KiB leading hole + 16 KiB reflinked incompressible data.
        {
            let mut f = fs::File::create(donor.join("sparse_mixed.bin")).unwrap();
            f.seek(SeekFrom::Start(16 * 1024)).unwrap();
            f.write_all(&payload16).unwrap();
            f.sync_data().unwrap();
            set_fixed_mtime(&donor.join("sparse_mixed.bin"));
        }
        reflink_copy::reflink(
            donor.join("sparse_mixed.bin"),
            target.join("sparse_mixed.bin"),
        )
        .unwrap();
        set_fixed_mtime(&target.join("sparse_mixed.bin"));

        // Independent pre-run verdicts.
        assert_eq!(
            probe_pair_sharing_fresh(&donor.join("partial.bin"), &target.join("partial.bin"))
                .unwrap(),
            Some(PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 28 * 1024,
                    unshared_bytes: 4 * 1024,
                },
                inode: InodeRelation::DistinctPrivateInode,
            })
        );
        assert_eq!(
            probe_pair_sharing_fresh(&donor.join("empty.bin"), &target.join("empty.bin")).unwrap(),
            Some(PairSharing {
                verdict: SharingVerdict::VacuousEmpty,
                inode: InodeRelation::DistinctPrivateInode,
            })
        );
        assert_eq!(
            probe_pair_sharing_fresh(
                &donor.join("sparse_all.bin"),
                &target.join("sparse_all.bin")
            )
            .unwrap(),
            Some(PairSharing {
                verdict: SharingVerdict::VacuousSparseHoles,
                inode: InodeRelation::DistinctPrivateInode,
            })
        );
        assert_eq!(
            probe_pair_sharing_fresh(
                &donor.join("sparse_mixed.bin"),
                &target.join("sparse_mixed.bin")
            )
            .unwrap(),
            Some(PairSharing {
                verdict: SharingVerdict::FullyShared {
                    shared_bytes: 16 * 1024
                },
                inode: InodeRelation::DistinctPrivateInode,
            })
        );

        let empty_ino = fs::symlink_metadata(target.join("empty.bin"))
            .unwrap()
            .ino();
        let sparse_ino = fs::symlink_metadata(target.join("sparse_all.bin"))
            .unwrap()
            .ino();
        let mixed_ino = fs::symlink_metadata(target.join("sparse_mixed.bin"))
            .unwrap()
            .ino();

        let policy = MirrorEffectPolicy::default()
            .with_replace_mode(ReplaceMode::AtomicStagedReplace)
            .with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            });
        let opts = ScopeOptions {
            copy_policy: CopyPolicy::ReflinkRequired,
            ..ScopeOptions::default()
        };

        // Run 1: repairs ONLY partial.bin; vacuous & already-shared stay untouched and separate.
        let run1 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts.clone())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(run1.lanes[0].outcome, LaneOutcome::Completed);
        let sh1 = run1.lanes[0]
            .accounting
            .sharing()
            .expect("row4 run1 sharing");
        assert_eq!(sh1.observation_probes, 4);
        assert_eq!(sh1.observed_fully_shared_files, 1);
        assert_eq!(sh1.observed_fully_shared_bytes, 16 * 1024);
        assert_eq!(sh1.observed_not_fully_shared_files, 1);
        assert_eq!(sh1.observed_not_fully_shared_shared_bytes, 28 * 1024);
        assert_eq!(sh1.observed_not_fully_shared_unshared_bytes, 4 * 1024);
        assert_eq!(sh1.observed_vacuous_files, 2);
        assert_eq!(sh1.observed_vacuous_empty_files, 1);
        assert_eq!(sh1.observed_vacuous_sparse_files, 1);
        assert_eq!(sh1.observed_vacuous_sparse_bytes, 64 * 1024);
        assert_eq!(sh1.sharing_renewals_attempted, 1);
        assert_eq!(sh1.sharing_renewals_installed, 1);
        assert_eq!(sh1.sharing_repairs_verified, 1);
        assert_eq!(sh1.repair_verification_probes, 1);
        assert_eq!(
            fs::symlink_metadata(target.join("empty.bin"))
                .unwrap()
                .ino(),
            empty_ino
        );
        assert_eq!(
            fs::symlink_metadata(target.join("sparse_all.bin"))
                .unwrap()
                .ino(),
            sparse_ino
        );
        assert_eq!(
            fs::symlink_metadata(target.join("sparse_mixed.bin"))
                .unwrap()
                .ino(),
            mixed_ino
        );

        // Run 2: 0 writes, 0 verification probes; vacuous still strictly separate from shared bytes!
        let run2 = SyncStream::bind(
            ObserveAll::including_one_sided(),
            policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert_eq!(run2.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(run2.lanes[0].accounting.progress.files_reflinked, 0);
        let sh2 = run2.lanes[0]
            .accounting
            .sharing()
            .expect("row4 run2 sharing");
        assert_eq!(sh2.observation_probes, 4);
        assert_eq!(sh2.observed_fully_shared_files, 2);
        assert_eq!(sh2.observed_fully_shared_bytes, 32 * 1024 + 16 * 1024);
        assert_eq!(sh2.observed_vacuous_files, 2);
        assert_eq!(sh2.observed_vacuous_empty_files, 1);
        assert_eq!(sh2.observed_vacuous_sparse_files, 1);
        assert_eq!(sh2.observed_vacuous_sparse_bytes, 64 * 1024);
        assert_eq!(sh2.repair_verification_probes, 0);
    }

    /// Row 5 (runtime clone failure): Incompatible Btrfs `+C` (No-CoW) target directory.
    /// Verifies known-negative detection followed by runtime `reflink_file` `EINVAL`,
    /// confirming Wave 2 `PreRetirement` (old file intact, 0 stages leaked) under
    /// `AtomicStagedReplace` vs `RetiredUnfilled` under `DirectReplace`, with 0 verification probes.
    #[test]
    fn w3_row5_incompatible_nocow_clone_staged_preserves_old_file_and_direct_reports_retired_unfilled()
     {
        use std::process::Command;

        let s = Scratch::new("w3-row5-nocow");
        let probe_dir = s.path("probe_nocow");
        let probe_donor = s.path("probe_donor.bin");
        fs::create_dir(&probe_dir).unwrap();
        let chattr_ok = Command::new("chattr")
            .arg("+C")
            .arg(&probe_dir)
            .status()
            .is_ok_and(|st| st.success());
        let payload = incompressible_bytes(32 * 1024, 0x2026_1222_5555_0001);
        let probe_incompat = chattr_ok && {
            write_file(&probe_donor, &payload);
            let dst = probe_dir.join("probe_dst.bin");
            reflink_copy::reflink(&probe_donor, &dst)
                .err()
                .is_some_and(|e| e.raw_os_error() == Some(libc::EINVAL))
        };
        if !probe_incompat {
            eprintln!(
                "SKIPPED: host filesystem/chattr does not exhibit Btrfs +C no-CoW FICLONE incompatibility"
            );
            return;
        }

        for (tag, sharing_policy) in [
            (
                "ensure",
                SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                },
            ),
            (
                "best_effort",
                SharingPolicy::BestEffortShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                },
            ),
        ] {
            // 1. AtomicStagedReplace -> PreRetirement, old file survives untouched, 0 stage residue!
            let donor_s = s.path(&format!("donor_staged_{tag}"));
            let target_s = s.path(&format!("target_staged_{tag}"));
            fs::create_dir(&donor_s).unwrap();
            fs::create_dir(&target_s).unwrap();
            assert!(
                Command::new("chattr")
                    .arg("+C")
                    .arg(&target_s)
                    .status()
                    .unwrap()
                    .success()
            );
            write_file(donor_s.join("data.bin"), &payload);
            write_file(target_s.join("data.bin"), &payload);
            set_fixed_mtime(&donor_s.join("data.bin"));
            set_fixed_mtime(&target_s.join("data.bin"));
            let old_ino = fs::symlink_metadata(target_s.join("data.bin"))
                .unwrap()
                .ino();

            let rep_staged = SyncStream::bind(
                ObserveAll::including_one_sided(),
                MirrorEffectPolicy::default()
                    .with_replace_mode(ReplaceMode::AtomicStagedReplace)
                    .with_sharing_policy(sharing_policy),
                &donor_s,
                vec![StreamLaneSpec::writer(
                    &target_s,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert!(
                matches!(rep_staged.lanes[0].outcome, LaneOutcome::Failed { .. }),
                "{tag} staged"
            );
            let err_s = rep_staged.lanes[0]
                .primary_effect_error
                .as_ref()
                .expect("staged error");
            assert_eq!(err_s.stage, "reflink_file", "{tag} staged");
            assert_eq!(
                err_s.kind,
                EffectErrorKind::Io {
                    kind: std::io::ErrorKind::InvalidInput,
                    raw_os_error: Some(libc::EINVAL),
                },
                "{tag} staged"
            );
            assert_eq!(
                err_s.disposition,
                FailureDisposition::PreRetirement,
                "{tag} staged"
            );
            assert_eq!(
                rep_staged.lanes[0].accounting.progress.files_reflinked, 0,
                "{tag} staged"
            );
            let sh_s = rep_staged.lanes[0]
                .accounting
                .sharing()
                .expect("staged sharing accounting");
            assert_eq!(sh_s.observed_not_fully_shared_files, 1, "{tag} staged");
            assert_eq!(sh_s.sharing_renewals_attempted, 1, "{tag} staged");
            assert_eq!(sh_s.sharing_renewals_installed, 0, "{tag} staged");
            assert_eq!(sh_s.sharing_repairs_verified, 0, "{tag} staged");
            assert_eq!(sh_s.repair_verification_probes, 0, "{tag} staged");
            assert_eq!(
                fs::symlink_metadata(target_s.join("data.bin"))
                    .unwrap()
                    .ino(),
                old_ino,
                "{tag} staged"
            );
            assert_eq!(
                fs::read(target_s.join("data.bin")).unwrap(),
                payload,
                "{tag} staged"
            );
            let leftovers: Vec<_> = fs::read_dir(&target_s)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with(".diff-dirs-leaf-")
                })
                .collect();
            assert!(
                leftovers.is_empty(),
                "{tag} staged: leftover stage files {leftovers:?}"
            );

            // 2. DirectReplace -> RetiredUnfilled, 0 installs, 0 verification probes!
            let donor_d = s.path(&format!("donor_direct_{tag}"));
            let target_d = s.path(&format!("target_direct_{tag}"));
            fs::create_dir(&donor_d).unwrap();
            fs::create_dir(&target_d).unwrap();
            assert!(
                Command::new("chattr")
                    .arg("+C")
                    .arg(&target_d)
                    .status()
                    .unwrap()
                    .success()
            );
            write_file(donor_d.join("data.bin"), &payload);
            write_file(target_d.join("data.bin"), &payload);
            set_fixed_mtime(&donor_d.join("data.bin"));
            set_fixed_mtime(&target_d.join("data.bin"));

            let rep_direct = SyncStream::bind(
                ObserveAll::including_one_sided(),
                MirrorEffectPolicy::default()
                    .with_replace_mode(ReplaceMode::DirectReplace)
                    .with_sharing_policy(sharing_policy),
                &donor_d,
                vec![StreamLaneSpec::writer(
                    &target_d,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert!(
                matches!(rep_direct.lanes[0].outcome, LaneOutcome::Failed { .. }),
                "{tag} direct"
            );
            let err_d = rep_direct.lanes[0]
                .primary_effect_error
                .as_ref()
                .expect("direct error");
            assert_eq!(err_d.stage, "reflink_file", "{tag} direct");
            assert_eq!(
                err_d.disposition,
                FailureDisposition::RetiredUnfilled,
                "{tag} direct"
            );
            assert_eq!(
                rep_direct.lanes[0].accounting.progress.files_reflinked, 0,
                "{tag} direct"
            );
            let sh_d = rep_direct.lanes[0]
                .accounting
                .sharing()
                .expect("direct sharing accounting");
            assert_eq!(sh_d.sharing_renewals_attempted, 1, "{tag} direct");
            assert_eq!(sh_d.sharing_renewals_installed, 0, "{tag} direct");
            assert_eq!(sh_d.repair_verification_probes, 0, "{tag} direct");
        }
    }

    /// Multi-receiver (`N=2`) `VerifyRepairedShared` repair of independent 64 KiB files across both
    /// `DirectReplace` and `AtomicStagedReplace`: verifies BOTH receivers `FullyShared` +
    /// `DistinctPrivateInode`, proves donor extents are probed ONCE and reused across peer
    /// observation + both post-repair verifications (`2N -> N`), and proves `st_dev` device
    /// identity is probed ONCE per walk.
    #[test]
    fn multi_receiver_ensure_shared_reuses_donor_extents_and_st_dev_cache() {
        use diff_dirs_transfer_sync::{DonorSharingCacheStats, probe_pair_sharing_fresh};
        use diff_dirs_tree_inspect::ObservationResources;
        use std::sync::Arc;

        let payload = incompressible_bytes(64 * 1024, 0x2026_1222_3333_0001);
        for (label, replace_mode) in [
            ("direct", ReplaceMode::DirectReplace),
            ("staged", ReplaceMode::AtomicStagedReplace),
        ] {
            let s = Scratch::new(&format!("multi-rx-reuse-{label}"));
            let donor = s.path("donor");
            let target_a = s.path("target_a");
            let target_b = s.path("target_b");
            fs::create_dir(&donor).unwrap();
            fs::create_dir(&target_a).unwrap();
            fs::create_dir(&target_b).unwrap();
            for dir in [&donor, &target_a, &target_b] {
                write_file(dir.join("blob.bin"), &payload);
                set_fixed_mtime(&dir.join("blob.bin"));
            }

            let resources = Arc::new(ObservationResources::default());
            let mut cfg = SyncStreamConfig::default();
            cfg.walker.resources = Some(Arc::clone(&resources));

            let policy = MirrorEffectPolicy::default()
                .with_replace_mode(replace_mode)
                .with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                });
            let opts = ScopeOptions {
                copy_policy: CopyPolicy::ReflinkRequired,
                ..ScopeOptions::default()
            };

            let report = SyncStream::bind(
                ObserveAll::including_one_sided(),
                policy,
                &donor,
                vec![
                    StreamLaneSpec::writer(&target_a, opts.clone()),
                    StreamLaneSpec::writer(&target_b, opts),
                ],
                cfg,
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            for (idx, target) in [(0, &target_a), (1, &target_b)] {
                assert_eq!(
                    report.lanes[idx].outcome,
                    LaneOutcome::Completed,
                    "{label} lane {idx}"
                );
                assert_eq!(
                    report.lanes[idx].accounting.progress.files_reflinked, 1,
                    "{label} lane {idx}"
                );
                let sh = report.lanes[idx]
                    .accounting
                    .sharing()
                    .expect("sharing accounting");
                assert_eq!(sh.observation_probes, 1, "{label} lane {idx}");
                assert_eq!(sh.sharing_renewals_attempted, 1, "{label} lane {idx}");
                assert_eq!(sh.sharing_renewals_installed, 1, "{label} lane {idx}");
                assert_eq!(sh.sharing_repairs_verified, 1, "{label} lane {idx}");
                assert_eq!(sh.repair_verification_probes, 1, "{label} lane {idx}");
                assert_eq!(sh.sharing_verification_unmet, 0, "{label} lane {idx}");
                assert_eq!(
                    probe_pair_sharing_fresh(&donor.join("blob.bin"), &target.join("blob.bin"))
                        .unwrap(),
                    Some(PairSharing {
                        verdict: SharingVerdict::FullyShared {
                            shared_bytes: 64 * 1024
                        },
                        inode: InodeRelation::DistinctPrivateInode,
                    }),
                    "{label} lane {idx} independent fresh check"
                );
            }

            // 1 donor FIEMAP total across 2 peer observations + 2 post-repair verifications!
            // Donor runs reused 3 times (lane 0 verify, lane 1 observe, lane 1 verify);
            // all 4 target FIEMAPs ran completely fresh.
            assert_eq!(
                report.sharing_donor_cache_stats(),
                DonorSharingCacheStats {
                    donor_fiemap_probes: 1,
                    donor_run_reuses: 3,
                    target_fiemap_probes: 4,
                },
                "{label}: donor extent map must be probed once and reused across observations and verifications"
            );

            // Per-walk st_dev cache probed device identity ONCE across donor + all targets.
            let (devices, hits, misses) = resources.layout_binding_cache_stats();
            assert_eq!(devices, 1, "{label}: single Btrfs st_dev");
            assert_eq!(
                misses, 1,
                "{label}: fstatfs/FS_INFO/SUBVOL_INFO must run once per st_dev"
            );
            assert_eq!(hits, 4, "{label}: all 4 target bindings hit cached st_dev");
        }
    }

    /// Regression (`diffdir-tree-coordinated-repair-binding`): a custom `EffectPolicy` that
    /// omits `validate_sharing_policy` and attempts `SharingPolicy::VerifyRepairedShared` under
    /// `CopyPolicy::Copy` MUST be rejected pre-mutation by `SelectionBuilder` (`InvalidChoice`),
    /// never bypassing `CopyPolicy::ReflinkRequired`.
    #[test]
    fn ensure_shared_custom_selector_cannot_bypass_reflink_required_copy_policy() {
        struct BypassValidationWithCopy {
            replace_mode: ReplaceMode,
        }

        impl EffectPolicy<()> for BypassValidationWithCopy {
            fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
                let strict = SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                };
                for idx in 0..builder.len() {
                    let decision =
                        builder.select_equal_file_sharing(idx, strict, self.replace_mode)?;
                    if decision.renew_reason().is_none() {
                        builder.keep(idx)?;
                    }
                }
                Ok(())
            }
        }

        let payload = incompressible_bytes(64 * 1024, 0x2026_1222_4444_0002);
        for (label, replace_mode) in [
            ("direct", ReplaceMode::DirectReplace),
            ("staged", ReplaceMode::AtomicStagedReplace),
        ] {
            let s = Scratch::new(&format!("bypass-reflink-rejected-{label}"));
            let donor = s.path("donor");
            let target = s.path("target");
            fs::create_dir(&donor).unwrap();
            fs::create_dir(&target).unwrap();
            write_file(donor.join("blob.bin"), &payload);
            write_file(target.join("blob.bin"), &payload);
            set_fixed_mtime(&donor.join("blob.bin"));
            set_fixed_mtime(&target.join("blob.bin"));
            let old_ino = fs::symlink_metadata(target.join("blob.bin")).unwrap().ino();

            let report = SyncStream::bind(
                ObserveAll::including_one_sided(),
                BypassValidationWithCopy { replace_mode },
                &donor,
                vec![StreamLaneSpec::writer(
                    &target,
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert!(
                matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
                "{label}"
            );
            let err = report.lanes[0]
                .primary_effect_error
                .as_ref()
                .expect("invalid choice error");
            assert_eq!(err.kind, EffectErrorKind::InvalidChoice, "{label}");
            assert_eq!(err.stage, "select", "{label}");
            assert_eq!(
                err.disposition,
                FailureDisposition::PreRetirement,
                "{label}"
            );
            assert_eq!(
                fs::symlink_metadata(target.join("blob.bin")).unwrap().ino(),
                old_ino,
                "{label}: rejected selection must leave target inode untouched"
            );
            assert_eq!(
                report.lanes[0].accounting.progress.files_copied, 0,
                "{label}"
            );
            assert_eq!(
                report.lanes[0].accounting.progress.files_reflinked, 0,
                "{label}"
            );
        }
    }

    /// Replay `adr-sharing0`'s two-inline-file custom-selector witness (forward, reversed, and
    /// interleaved with an unrelated third-file `renew_owned`) via atomic
    /// `select_equal_file_sharing`, PLUS `recheck2`'s counterexample proving that repeating
    /// `select_equal_file_sharing` (even with `Disabled` or `EnsurePrivateInode`), `keep`, or
    /// `renew_owned` on an already-claimed slot fails immediately with `InvalidChoice` without
    /// cancelling verification or mutating accounting.
    #[test]
    fn adr_sharing0_two_inline_atomic_custom_selector_and_recheck2_redecision_rejection() {
        use diff_dirs_transfer_sync::probe_pair_sharing_fresh;

        #[derive(Clone, Copy)]
        enum Order {
            Forward,
            Reversed,
            InterleavedUnrelated,
        }

        struct CustomAtomicSelector {
            order: Order,
            replace_mode: ReplaceMode,
        }

        impl EffectPolicy<()> for CustomAtomicSelector {
            fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
                let policy = SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Renew,
                };
                builder.validate_sharing_policy(policy, false)?;
                let mut indices: Vec<usize> = (0..builder.len()).collect();
                if matches!(self.order, Order::Reversed) {
                    indices.reverse();
                }
                for idx in indices {
                    let name = builder.entry(idx).name.to_string_lossy().into_owned();
                    if matches!(self.order, Order::InterleavedUnrelated)
                        && name == "c_unrelated.bin"
                    {
                        builder.renew_owned(idx, self.replace_mode, "unrelated_manual_renew")?;
                        continue;
                    }
                    let d = builder.select_equal_file_sharing(idx, policy, self.replace_mode)?;
                    if d.renew_reason().is_none() {
                        builder.keep(idx)?;
                    }
                }
                Ok(())
            }
        }

        for (order_label, order) in [
            ("forward", Order::Forward),
            ("reversed", Order::Reversed),
            ("interleaved", Order::InterleavedUnrelated),
        ] {
            for (mode_label, replace_mode, expected_disp) in [
                (
                    "staged",
                    ReplaceMode::AtomicStagedReplace,
                    FailureDisposition::PreRetirement,
                ),
                (
                    "direct",
                    ReplaceMode::DirectReplace,
                    FailureDisposition::InstalledVerificationUnmet,
                ),
            ] {
                let label = format!("{order_label}-{mode_label}");
                let s = Scratch::new(&format!("adr-sharing0-{label}"));
                let donor = s.path("donor");
                let target = s.path("target");
                fs::create_dir(&donor).unwrap();
                fs::create_dir(&target).unwrap();
                let inline_a = [b'a'; 64];
                let inline_b = [b'b'; 64];
                for dir in [&donor, &target] {
                    write_file(dir.join("a_inline.bin"), &inline_a);
                    write_file(dir.join("b_inline.bin"), &inline_b);
                    set_fixed_mtime(&dir.join("a_inline.bin"));
                    set_fixed_mtime(&dir.join("b_inline.bin"));
                    if matches!(order, Order::InterleavedUnrelated) {
                        write_file(dir.join("c_unrelated.bin"), &[b'c'; 64]);
                        set_fixed_mtime(&dir.join("c_unrelated.bin"));
                    }
                }

                // Confirm Btrfs inline precondition.
                assert_eq!(
                    probe_pair_sharing_fresh(
                        &donor.join("a_inline.bin"),
                        &target.join("a_inline.bin")
                    )
                    .unwrap(),
                    Some(PairSharing {
                        verdict: SharingVerdict::Unknown(SharingUnknownReason::Inline),
                        inode: InodeRelation::DistinctPrivateInode,
                    }),
                    "{label}"
                );
                let old_a_ino = fs::symlink_metadata(target.join("a_inline.bin"))
                    .unwrap()
                    .ino();
                let old_b_ino = fs::symlink_metadata(target.join("b_inline.bin"))
                    .unwrap()
                    .ino();

                let report = SyncStream::bind(
                    ObserveAll::including_one_sided(),
                    CustomAtomicSelector {
                        order,
                        replace_mode,
                    },
                    &donor,
                    vec![StreamLaneSpec::writer(
                        &target,
                        ScopeOptions {
                            copy_policy: CopyPolicy::ReflinkRequired,
                            ..ScopeOptions::default()
                        },
                    )],
                    SyncStreamConfig::default(),
                )
                .unwrap()
                .run_to_completion()
                .unwrap();

                assert!(
                    matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
                    "{label}: inline verification obligation MUST NOT be lost! got {:?}",
                    report.lanes[0].outcome
                );
                let err = report.lanes[0]
                    .primary_effect_error
                    .as_ref()
                    .expect("verification error");
                assert_eq!(err.stage, "verify_sharing", "{label}");
                assert_eq!(err.disposition, expected_disp, "{label}");
                let sh = report.lanes[0]
                    .accounting
                    .sharing()
                    .expect("sharing accounting");
                assert_eq!(
                    sh.observed_unknown_files, 2,
                    "{label}: both inline files observed"
                );
                assert_eq!(
                    sh.repair_verification_probes, 1,
                    "{label}: failed on first verified inline slot"
                );
                assert_eq!(sh.sharing_repairs_verified, 0, "{label}");
                assert_eq!(sh.sharing_verification_unmet, 1, "{label}");

                if replace_mode == ReplaceMode::AtomicStagedReplace {
                    assert_eq!(sh.sharing_renewals_installed, 0, "{label}");
                    assert_eq!(
                        fs::symlink_metadata(target.join("a_inline.bin"))
                            .unwrap()
                            .ino(),
                        old_a_ino,
                        "{label}: staged verification failure must preserve a_inline.bin inode"
                    );
                    assert_eq!(
                        fs::symlink_metadata(target.join("b_inline.bin"))
                            .unwrap()
                            .ino(),
                        old_b_ino,
                        "{label}: staged verification failure must preserve b_inline.bin inode"
                    );
                } else {
                    assert_eq!(
                        sh.sharing_renewals_installed, 1,
                        "{label}: direct mode installs then reports unmet"
                    );
                }
            }
        }

        // Recheck2 counterexample: once `select_equal_file_sharing` claims a slot for renewal,
        // a second call with `Disabled`, `EnsurePrivateInode`, `VerifyRepairedShared`, `keep`,
        // or `renew_owned` MUST fail immediately with `InvalidChoice` in BOTH preview and
        // execution without touching accounting, cancelling verification, or mutating disk!
        #[derive(Clone, Copy)]
        enum SecondCall {
            SelectDisabled,
            SelectEnsurePrivateInode,
            SelectVerifyRepaired,
            Keep,
            RenewOwned,
        }

        struct RedecideSameSlotPolicy {
            second: SecondCall,
        }

        impl EffectPolicy<()> for RedecideSameSlotPolicy {
            fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
                let strong = SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Renew,
                };
                builder.validate_sharing_policy(strong, false)?;
                for idx in 0..builder.len() {
                    let first = builder.select_equal_file_sharing(
                        idx,
                        strong,
                        ReplaceMode::AtomicStagedReplace,
                    )?;
                    assert!(
                        first.renew_reason().is_some(),
                        "precondition: inline slot must renew"
                    );
                    match self.second {
                        SecondCall::SelectDisabled => {
                            let _ = builder.select_equal_file_sharing(
                                idx,
                                SharingPolicy::Disabled,
                                ReplaceMode::AtomicStagedReplace,
                            )?;
                        }
                        SecondCall::SelectEnsurePrivateInode => {
                            let _ = builder.select_equal_file_sharing(
                                idx,
                                SharingPolicy::EnsurePrivateInode,
                                ReplaceMode::AtomicStagedReplace,
                            )?;
                        }
                        SecondCall::SelectVerifyRepaired => {
                            let _ = builder.select_equal_file_sharing(
                                idx,
                                strong,
                                ReplaceMode::AtomicStagedReplace,
                            )?;
                        }
                        SecondCall::Keep => builder.keep(idx)?,
                        SecondCall::RenewOwned => builder.renew_owned(
                            idx,
                            ReplaceMode::AtomicStagedReplace,
                            "manual_override",
                        )?,
                    }
                }
                Ok(())
            }
        }

        for (second_label, second) in [
            ("select_disabled", SecondCall::SelectDisabled),
            (
                "select_ensure_private_inode",
                SecondCall::SelectEnsurePrivateInode,
            ),
            ("select_verify_repaired", SecondCall::SelectVerifyRepaired),
            ("keep", SecondCall::Keep),
            ("renew_owned", SecondCall::RenewOwned),
        ] {
            let s = Scratch::new(&format!("recheck2-redecide-{second_label}"));
            let donor = s.path("donor");
            let target = s.path("target");
            fs::create_dir(&donor).unwrap();
            fs::create_dir(&target).unwrap();
            write_file(donor.join("a_inline.bin"), &[b'a'; 64]);
            write_file(target.join("a_inline.bin"), &[b'a'; 64]);
            set_fixed_mtime(&donor.join("a_inline.bin"));
            set_fixed_mtime(&target.join("a_inline.bin"));
            let old_ino = fs::symlink_metadata(target.join("a_inline.bin"))
                .unwrap()
                .ino();

            // 1. Preview rejects repeated selection with InvalidChoice.
            let mut walker = Walker::bind_roots(
                ObserveAll::paired_only(),
                &donor,
                vec![LaneSpec::new(&target)],
            )
            .unwrap();
            while let Some(step) = walker.next_step().unwrap() {
                if let Step::Group(mut visit) = step {
                    if visit.relative().as_os_str().is_empty() {
                        let lane = visit.lane_mut(0).unwrap();
                        let err = SelectionBuilder::preview_with_options(
                            lane,
                            &RedecideSameSlotPolicy { second },
                            diff_dirs_transfer_sync::XattrSyncPolicy::Disabled,
                            Some(CopyPolicy::ReflinkRequired),
                        )
                        .unwrap_err();
                        assert_eq!(err.kind, EffectErrorKind::InvalidChoice, "{second_label}");
                        assert_eq!(err.stage, "select", "{second_label}");
                    }
                    visit.commit_default();
                }
            }

            // 2. Execution rejects repeated selection pre-mutation with InvalidChoice,
            //    preserving target inode and zero installs.
            let rep = SyncStream::bind(
                ObserveAll::including_one_sided(),
                RedecideSameSlotPolicy { second },
                &donor,
                vec![StreamLaneSpec::writer(
                    &target,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();
            assert!(
                matches!(rep.lanes[0].outcome, LaneOutcome::Failed { .. }),
                "{second_label}"
            );
            let err = rep.lanes[0]
                .primary_effect_error
                .as_ref()
                .expect("invalid choice error");
            assert_eq!(err.kind, EffectErrorKind::InvalidChoice, "{second_label}");
            assert_eq!(err.stage, "select", "{second_label}");
            assert_eq!(
                err.disposition,
                FailureDisposition::PreRetirement,
                "{second_label}"
            );
            assert_eq!(
                fs::symlink_metadata(target.join("a_inline.bin"))
                    .unwrap()
                    .ino(),
                old_ino,
                "{second_label}: target inode must remain untouched"
            );
            assert_eq!(
                rep.lanes[0].accounting.progress.files_reflinked, 0,
                "{second_label}"
            );
        }
    }

    /// Regression (`diffdir-tree-coordinated-repair-binding`): `mtime`-only comparison recipe with
    /// 64 B donor vs 63 B hardlinked receiver (outside alias, `nlink == 2`) MUST NOT bypass
    /// `SharingPolicy::VerifyRepairedShared { require_private_inode: true, .. }` as `NotApplicable`.
    #[test]
    fn mtime_only_unequal_length_hardlinked_receiver_is_privatized_under_ensure_shared() {
        use diff_dirs_tree_inspect::{ComparisonRecipe, StatChecks};

        struct MtimeOnlyObs;
        impl ObservationPolicy for MtimeOnlyObs {
            type Context = ();
            fn bind_root(
                &self,
                _root: diff_dirs_tree_inspect::RootBinding<'_>,
            ) -> Result<
                diff_dirs_tree_inspect::RootAdmission<()>,
                diff_dirs_tree_inspect::PolicyError,
            > {
                Ok(diff_dirs_tree_inspect::RootAdmission::Enter {
                    context: (),
                    sides: Sides::BOTH,
                })
            }
            fn shape(
                &self,
                _ctx: &(),
                input: diff_dirs_tree_inspect::ShapeInput<'_>,
            ) -> Result<
                diff_dirs_tree_inspect::ShapeDecision<()>,
                diff_dirs_tree_inspect::PolicyError,
            > {
                let _ = input;
                Ok(diff_dirs_tree_inspect::ShapeDecision::compare(
                    ComparisonRecipe::stat(StatChecks::MTIME),
                    diff_dirs_tree_inspect::SideDemands::default(),
                ))
            }
        }

        // 1. VerifyRepairedShared { require_private_inode: true, on_unknown: Keep } on 64 B donor vs
        //    63 B hardlinked receiver -> privatized (nlink==1, distinct inode, outside keeps 63 B).
        {
            let s = Scratch::new("mtime-unequal-ensure-keep");
            let donor = s.path("donor");
            let target = s.path("target");
            let outside = s.path("outside.bin");
            fs::create_dir(&donor).unwrap();
            fs::create_dir(&target).unwrap();
            write_file(donor.join("x"), &[b'd'; 64]);
            write_file(target.join("x"), &[b'r'; 63]);
            set_fixed_mtime(&donor.join("x"));
            set_fixed_mtime(&target.join("x"));
            fs::hard_link(target.join("x"), &outside).unwrap();
            let outside_ino = fs::symlink_metadata(&outside).unwrap().ino();
            assert_eq!(fs::symlink_metadata(target.join("x")).unwrap().nlink(), 2);

            let rep = SyncStream::bind(
                MtimeOnlyObs,
                MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Keep,
                }),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert_eq!(rep.lanes[0].outcome, LaneOutcome::Completed);
            let tgt_meta = fs::symlink_metadata(target.join("x")).unwrap();
            assert_eq!(tgt_meta.len(), 64);
            assert_eq!(tgt_meta.nlink(), 1);
            assert_ne!(
                tgt_meta.ino(),
                outside_ino,
                "receiver must get a private inode"
            );
            assert_eq!(fs::read(target.join("x")).unwrap(), vec![b'd'; 64]);
            let out_meta = fs::symlink_metadata(&outside).unwrap();
            assert_eq!(out_meta.len(), 63);
            assert_eq!(out_meta.nlink(), 1);
            assert_eq!(fs::read(&outside).unwrap(), vec![b'r'; 63]);
            let sh = rep.lanes[0]
                .accounting
                .sharing()
                .expect("sharing accounting");
            assert_eq!(sh.observed_linked_target_files, 1);
            assert_eq!(sh.privacy_renewals_attempted, 1);
            assert_eq!(sh.privacy_renewals_installed, 1);
            assert_eq!(sh.sharing_verification_unmet, 0);
        }

        // 2. VerifyRepairedShared { require_private_inode: true, on_unknown: Renew } under DirectReplace
        //    on 64 B inline donor vs 63 B hardlinked receiver: receiver IS privatized (outside
        //    hardlink broken, outside keeps 63 B untouched), AND reports InstalledVerificationUnmet
        //    because the 64 B inline donor cannot establish verified shared extents!
        {
            let s = Scratch::new("mtime-unequal-ensure-renew-inline");
            let donor = s.path("donor");
            let target = s.path("target");
            let outside = s.path("outside.bin");
            fs::create_dir(&donor).unwrap();
            fs::create_dir(&target).unwrap();
            write_file(donor.join("x"), &[b'd'; 64]);
            write_file(target.join("x"), &[b'r'; 63]);
            set_fixed_mtime(&donor.join("x"));
            set_fixed_mtime(&target.join("x"));
            fs::hard_link(target.join("x"), &outside).unwrap();
            let outside_ino = fs::symlink_metadata(&outside).unwrap().ino();

            let rep = SyncStream::bind(
                MtimeOnlyObs,
                MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                    require_private_inode: true,
                    on_unknown: UnknownSharingAction::Renew,
                }),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert!(matches!(rep.lanes[0].outcome, LaneOutcome::Failed { .. }));
            let err = rep.lanes[0]
                .primary_effect_error
                .as_ref()
                .expect("verification error");
            assert_eq!(err.stage, "verify_sharing");
            assert_eq!(
                err.disposition,
                FailureDisposition::InstalledVerificationUnmet
            );
            let tgt_meta = fs::symlink_metadata(target.join("x")).unwrap();
            assert_eq!(tgt_meta.len(), 64);
            assert_eq!(tgt_meta.nlink(), 1);
            assert_ne!(
                tgt_meta.ino(),
                outside_ino,
                "outside hardlink MUST be broken"
            );
            assert_eq!(fs::read(&outside).unwrap(), vec![b'r'; 63]);
            assert_eq!(fs::symlink_metadata(&outside).unwrap().nlink(), 1);
            let sh = rep.lanes[0]
                .accounting
                .sharing()
                .expect("sharing accounting");
            assert_eq!(sh.privacy_renewals_installed, 1);
            assert_eq!(sh.sharing_verification_unmet, 1);
        }
    }

    /// Cold-cache fallback on `probe_pair_sharing_verify_repaired`: when `donor_sharing` is
    /// empty before post-repair verification, donor is probed fresh ONCE (`N=2` -> `N + 1`
    /// total FIEMAPs instead of `2N`) and reused across remaining peers while still catching
    /// unshared targets.
    #[test]
    fn verify_repaired_cold_donor_cache_probes_once_and_reuses_across_peers() {
        use diff_dirs_transfer_sync::{
            DonorSharingCache, DonorSharingCacheStats, probe_pair_sharing_verify_repaired,
        };
        use diff_dirs_tree_inspect::ObservationResources;
        use std::process::Command;

        let s = Scratch::new("verify-cold-cache");
        let donor = s.path("donor.bin");
        let rx1 = s.path("rx1.bin");
        let rx2 = s.path("rx2.bin");
        let unshared = s.path("unshared.bin");
        let payload = incompressible_bytes(64 * 1024, 0x2026_1222_5555_0003);
        write_file(&donor, &payload);
        write_file(&unshared, &payload);
        assert!(
            Command::new("cp")
                .arg("--reflink=always")
                .arg(&donor)
                .arg(&rx1)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("cp")
                .arg("--reflink=always")
                .arg(&donor)
                .arg(&rx2)
                .status()
                .unwrap()
                .success()
        );

        let resources = ObservationResources::default();
        let mut cache = DonorSharingCache::new();
        assert!(cache.is_empty());

        let p1 = probe_pair_sharing_verify_repaired(0, &donor, &rx1, &mut cache, &resources)
            .unwrap()
            .unwrap();
        let p2 = probe_pair_sharing_verify_repaired(0, &donor, &rx2, &mut cache, &resources)
            .unwrap()
            .unwrap();
        let p3 = probe_pair_sharing_verify_repaired(0, &donor, &unshared, &mut cache, &resources)
            .unwrap()
            .unwrap();

        let expected_shared = PairSharing {
            verdict: SharingVerdict::FullyShared {
                shared_bytes: 64 * 1024,
            },
            inode: InodeRelation::DistinctPrivateInode,
        };
        assert_eq!(p1, expected_shared);
        assert_eq!(p2, expected_shared);
        assert_eq!(
            p3,
            PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 0,
                    unshared_bytes: 64 * 1024,
                },
                inode: InodeRelation::DistinctPrivateInode,
            }
        );
        assert_eq!(
            cache.stats(),
            DonorSharingCacheStats {
                donor_fiemap_probes: 1,
                donor_run_reuses: 2,
                target_fiemap_probes: 3,
            }
        );
    }
}

// ============================================================================
// Tier 1 #3 & #4 Regressions: Focused-Manifest Authorization & VerifyRepairedShared
// ============================================================================

/// Regression (Tier 1 #3a): Duplicate basename declarations with conflicting roles or
/// request masks in `DeclaredDirectory::Focused` (in BOTH orders) or `DeclaredDirectory::Exact`
/// MUST fail cleanly with `InvalidInput` BEFORE any slot admission or filesystem mutation,
/// while exact identical duplicates succeed idempotently.
#[test]
fn focused_and_exact_conflicting_duplicate_basenames_fail_closed_without_mutation() {
    use diff_dirs_tree_inspect::observation::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    let s = Scratch::new("tier1-focused-dup-bypass");

    // 1. Focused-union deletion bypass in BOTH orders: donor empty, T/a file.
    for (tag, entries) in [
        (
            "route_then_endpoint",
            vec![
                FocusedEntry::route_only("a", true, true),
                FocusedEntry::endpoint("a", false, true),
            ],
        ),
        (
            "endpoint_then_route",
            vec![
                FocusedEntry::endpoint("a", false, true),
                FocusedEntry::route_only("a", true, true),
            ],
        ),
    ] {
        let donor = s.path(&format!("donor-{tag}"));
        let target = s.path(&format!("target-{tag}"));
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();
        write_file(target.join("a"), b"must-survive");

        let mut manifest = BTreeMap::new();
        manifest.insert(PathBuf::new(), DeclaredDirectory::Focused(entries));

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: DirectoryInput::manifest(manifest),
                    ..WalkerConfig::default()
                },
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        match &report.lanes[0].outcome {
            LaneOutcome::Failed { primary, .. } => {
                assert_eq!(primary.stage, "declared", "{tag}");
                let is_invalid_input = primary.source.as_deref().is_some_and(|e| {
                    matches!(
                        e,
                        diff_dirs_tree_inspect::Error::Io { source, .. }
                            if source.kind() == std::io::ErrorKind::InvalidInput
                    )
                });
                assert!(
                    is_invalid_input,
                    "{tag}: expected InvalidInput, got {primary:?}"
                );
            }
            other => panic!("{tag}: expected Failed(InvalidInput), got {other:?}"),
        }
        assert_eq!(
            report.lanes[0].accounting.progress.files_removed, 0,
            "{tag}"
        );
        assert_eq!(
            fs::read(target.join("a")).unwrap(),
            b"must-survive",
            "{tag}: T/a must survive untouched"
        );
    }

    // 2. Collapse-variant focused-union bypass: S/a file, T/a/hidden file,
    //    Focused([route_only("a", true, true), endpoint("a", true, false)]) + "a" -> Exact([]).
    {
        let donor = s.path("donor-collapse-dup");
        let target = s.path("target-collapse-dup");
        fs::create_dir(&donor).unwrap();
        write_file(donor.join("a"), b"donor-leaf");
        write_file(target.join("a/hidden"), b"hidden-must-survive");

        let mut manifest = BTreeMap::new();
        manifest.insert(
            PathBuf::new(),
            DeclaredDirectory::Focused(vec![
                FocusedEntry::route_only("a", true, true),
                FocusedEntry::endpoint("a", true, false),
            ]),
        );
        manifest.insert(PathBuf::from("a"), DeclaredDirectory::Exact(Vec::new()));

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: DirectoryInput::manifest(manifest),
                    ..WalkerConfig::default()
                },
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert!(matches!(
            report.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        assert_eq!(report.lanes[0].accounting.progress.files_removed, 0);
        assert_eq!(
            fs::read(target.join("a/hidden")).unwrap(),
            b"hidden-must-survive"
        );
    }

    // 3. Exact conflicting duplicate [(a, true, true), (a, false, true)] fails with InvalidInput and preserves T/a.
    {
        let donor = s.path("donor-exact-dup");
        let target = s.path("target-exact-dup");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();
        write_file(target.join("a"), b"exact-must-survive");

        let mut manifest = BTreeMap::new();
        manifest.insert(
            PathBuf::new(),
            DeclaredDirectory::Exact(vec![
                DeclaredEntry {
                    name: "a".into(),
                    source_requested: true,
                    target_requested: true,
                },
                DeclaredEntry {
                    name: "a".into(),
                    source_requested: false,
                    target_requested: true,
                },
            ]),
        );

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: DirectoryInput::manifest(manifest),
                    ..WalkerConfig::default()
                },
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        match &report.lanes[0].outcome {
            LaneOutcome::Failed { primary, .. } => {
                let is_invalid_input = primary.source.as_deref().is_some_and(|e| {
                    matches!(
                        e,
                        diff_dirs_tree_inspect::Error::Io { source, .. }
                            if source.kind() == std::io::ErrorKind::InvalidInput
                    )
                });
                assert!(is_invalid_input, "expected InvalidInput, got {primary:?}");
            }
            other => panic!("expected Failed(InvalidInput), got {other:?}"),
        }
        assert_eq!(report.lanes[0].accounting.progress.files_removed, 0);
        assert_eq!(fs::read(target.join("a")).unwrap(), b"exact-must-survive");
    }

    // 4. Identical duplicate [endpoint("a", true, true), endpoint("a", true, true)] succeeds idempotently.
    {
        let donor = s.path("donor-identical-dup");
        let target = s.path("target-identical-dup");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();
        write_file(target.join("a"), b"removable");

        let mut manifest = BTreeMap::new();
        manifest.insert(
            PathBuf::new(),
            DeclaredDirectory::Focused(vec![
                FocusedEntry::endpoint("a", true, true),
                FocusedEntry::endpoint("a", true, true),
            ]),
        );

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: DirectoryInput::manifest(manifest),
                    ..WalkerConfig::default()
                },
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(report.lanes[0].accounting.progress.files_removed, 1);
        assert!(!target.join("a").exists());
    }
}

/// Regression (Tier 1 #3b): `Collapse` (directory -> leaf) MUST refuse with `EffectErrorKind::Refused`
/// BEFORE touching disk whenever a `DirectoryInput::Manifest` narrows focus at or below the
/// collapsed directory, and MUST succeed cleanly once that narrowing is removed.
#[test]
fn narrowed_manifest_focus_refuses_collapse_and_unrestricted_subtree_allows_collapse() {
    use diff_dirs_tree_inspect::observation::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    let s = Scratch::new("tier1-narrowed-collapse");
    let donor = s.path("donor");
    write_file(donor.join("a"), b"donor-replacement-file");

    // 1. Root PhysicalSubtree + narrowing "a" -> Focused([route_only("hidden", true, true)])
    //    AND 2. Root PhysicalSubtree + narrowing "a" -> Exact([])
    //    AND 3. Root PhysicalSubtree + deeper narrowing "a/sub" -> Exact([])
    let cases: Vec<(&str, PathBuf, BTreeMap<PathBuf, DeclaredDirectory>)> = vec![
        (
            "focused_route_only",
            PathBuf::from("a/hidden"),
            BTreeMap::from([
                (PathBuf::new(), DeclaredDirectory::PhysicalSubtree),
                (
                    PathBuf::from("a"),
                    DeclaredDirectory::Focused(vec![FocusedEntry::route_only(
                        "hidden", true, true,
                    )]),
                ),
            ]),
        ),
        (
            "exact_empty",
            PathBuf::from("a/hidden"),
            BTreeMap::from([
                (PathBuf::new(), DeclaredDirectory::PhysicalSubtree),
                (PathBuf::from("a"), DeclaredDirectory::Exact(Vec::new())),
            ]),
        ),
        (
            "deeper_exact_sub",
            PathBuf::from("a/sub/hidden"),
            BTreeMap::from([
                (PathBuf::new(), DeclaredDirectory::PhysicalSubtree),
                (PathBuf::from("a/sub"), DeclaredDirectory::Exact(Vec::new())),
            ]),
        ),
    ];

    for (tag, hidden_rel, manifest) in cases {
        let target = s.path(&format!("target-{tag}"));
        write_file(target.join(&hidden_rel), b"preserved-by-narrowing");

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: DirectoryInput::manifest(manifest),
                    ..WalkerConfig::default()
                },
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert!(
            matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
            "{tag}: narrowed collapse must fail lane"
        );
        assert_eq!(
            report.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| &e.kind),
            Some(&EffectErrorKind::Refused),
            "{tag}: narrowed collapse must emit EffectErrorKind::Refused"
        );
        assert_eq!(
            report.lanes[0].accounting.progress.files_removed, 0,
            "{tag}"
        );
        assert_eq!(
            report.lanes[0].accounting.progress.directories_removed, 0,
            "{tag}"
        );
        assert!(
            target.join("a").is_dir(),
            "{tag}: T/a directory must survive untouched"
        );
        assert_eq!(
            fs::read(target.join(&hidden_rel)).unwrap(),
            b"preserved-by-narrowing",
            "{tag}: hidden descendant must survive untouched"
        );
    }

    // 4. Removing the narrowing on "a" (root PhysicalSubtree only): Collapse succeeds cleanly!
    {
        let target = s.path("target-unrestricted");
        write_file(
            target.join("a/hidden"),
            b"removable-under-unrestricted-subtree",
        );

        let manifest = BTreeMap::from([(PathBuf::new(), DeclaredDirectory::PhysicalSubtree)]);
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: DirectoryInput::manifest(manifest),
                    ..WalkerConfig::default()
                },
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert!(target.join("a").is_file());
        assert_eq!(
            fs::read(target.join("a")).unwrap(),
            b"donor-replacement-file"
        );
    }
}

/// Regression (Tier 1 #4): `SharingPolicy::VerifyRepairedShared` MUST fail loud with `EffectErrorKind::InvalidChoice`
/// and 0 writes when combined with `renew_equal_files: true` or with any `CopyPolicy` other than
/// `CopyPolicy::ReflinkRequired` (`CopyPolicy::Copy` or `CopyPolicy::ReflinkOrCopy`).
#[test]
fn ensure_shared_rejects_renew_equal_files_and_non_reflink_required_copy_policies() {
    use diff_dirs_transfer_sync::{SharingPolicy, UnknownSharingAction};
    use std::time::{Duration, SystemTime};

    let s = Scratch::new("tier1-ensure-shared-invalid-configs");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();
    write_file(donor.join("same.bin"), b"identical-content");
    write_file(target.join("same.bin"), b"identical-content");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    fs::File::options()
        .write(true)
        .open(donor.join("same.bin"))
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    fs::File::options()
        .write(true)
        .open(target.join("same.bin"))
        .unwrap()
        .set_modified(mtime)
        .unwrap();

    #[cfg(unix)]
    let orig_ino = {
        use std::os::unix::fs::MetadataExt;
        fs::symlink_metadata(target.join("same.bin")).unwrap().ino()
    };

    let sharing = SharingPolicy::VerifyRepairedShared {
        require_private_inode: true,
        on_unknown: UnknownSharingAction::Keep,
    };

    // 1. renew_equal_files: true + SharingPolicy::VerifyRepairedShared -> InvalidChoice, 0 writes.
    {
        let policy = MirrorEffectPolicy::default()
            .with_renew_equal_files(true)
            .with_sharing_policy(sharing);
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            policy,
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkRequired,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert!(matches!(
            report.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        assert_eq!(
            report.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| &e.kind),
            Some(&EffectErrorKind::InvalidChoice)
        );
        assert_eq!(report.lanes[0].accounting.renewed_owned, 0);
        assert_eq!(report.lanes[0].accounting.progress.files_reflinked, 0);
        assert_eq!(report.lanes[0].accounting.progress.files_copied, 0);
    }

    // 2. CopyPolicy::Copy and CopyPolicy::ReflinkOrCopy + SharingPolicy::VerifyRepairedShared -> InvalidChoice, 0 writes.
    for cp in [CopyPolicy::Copy, CopyPolicy::ReflinkOrCopy] {
        let policy = MirrorEffectPolicy::default().with_sharing_policy(sharing);
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            policy,
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: cp,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert!(
            matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
            "{cp:?}"
        );
        assert_eq!(
            report.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| &e.kind),
            Some(&EffectErrorKind::InvalidChoice),
            "{cp:?}"
        );
        assert_eq!(report.lanes[0].accounting.renewed_owned, 0, "{cp:?}");
        assert_eq!(
            report.lanes[0].accounting.progress.files_reflinked, 0,
            "{cp:?}"
        );
        assert_eq!(
            report.lanes[0].accounting.progress.files_copied, 0,
            "{cp:?}"
        );
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            fs::symlink_metadata(target.join("same.bin")).unwrap().ino(),
            orig_ino,
            "target file must remain completely untouched after invalid VerifyRepairedShared configs"
        );
    }
}

/// Regression (Tier 1 #4): Without the `file-comparison` backend, `SharingPolicy::VerifyRepairedShared`
/// (even with `on_unknown: UnknownSharingAction::Keep`) MUST fail loud with `EffectErrorKind::Unsupported`
/// instead of silently turning into a no-op!
#[cfg(not(feature = "file-comparison"))]
#[test]
fn ensure_shared_without_file_comparison_fails_loud_with_unsupported_even_on_keep() {
    use diff_dirs_transfer_sync::{SharingPolicy, UnknownSharingAction};
    use std::time::{Duration, SystemTime};

    let s = Scratch::new("tier1-ensure-shared-no-fc-loud");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();
    write_file(donor.join("unshared.bin"), b"independent-equal-copy-bytes");
    write_file(target.join("unshared.bin"), b"independent-equal-copy-bytes");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    fs::File::options()
        .write(true)
        .open(donor.join("unshared.bin"))
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    fs::File::options()
        .write(true)
        .open(target.join("unshared.bin"))
        .unwrap()
        .set_modified(mtime)
        .unwrap();

    let policy = MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
        require_private_inode: true,
        on_unknown: UnknownSharingAction::Keep,
    });
    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        policy,
        &donor,
        vec![StreamLaneSpec::writer(
            &target,
            ScopeOptions {
                copy_policy: CopyPolicy::ReflinkRequired,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert!(
        matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
        "VerifyRepairedShared without file-comparison MUST NOT silently succeed"
    );
    assert_eq!(
        report.lanes[0]
            .primary_effect_error
            .as_ref()
            .map(|e| &e.kind),
        Some(&EffectErrorKind::Unsupported),
        "VerifyRepairedShared without file-comparison MUST fail with EffectErrorKind::Unsupported"
    );
    assert_eq!(report.lanes[0].accounting.renewed_owned, 0);
    assert_eq!(report.lanes[0].accounting.progress.files_reflinked, 0);
    assert_eq!(report.lanes[0].accounting.progress.files_copied, 0);
}

/// Wave 3 Part 1/2: Without `file-comparison`, `SharingPolicy::VerifyRepairedShared` MUST fail before
/// ANY mutation even when dirty entries (`fresh.txt`, `changed.txt`, `stale.txt`) precede or
/// replace equal files, and previews MUST reject identically while `Disabled` still succeeds.
#[cfg(not(feature = "file-comparison"))]
#[test]
fn w3_sharing_validation_rejects_unavailable_backend_before_any_mutation_even_with_dirty_entries() {
    use diff_dirs_transfer_sync::{
        SharingPolicy, SharingValidation, UnknownSharingAction, XattrSyncPolicy,
        pair_sharing_backend_available,
    };

    assert!(!pair_sharing_backend_available());

    let s = Scratch::new("w3-sharing-no-fc-premutation");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();
    // Deliberately NO equal files at root — only create, replace, and delete work!
    write_file(donor.join("fresh.txt"), b"brand-new");
    write_file(donor.join("changed.txt"), b"donor-new");
    write_file(target.join("changed.txt"), b"target-old");
    write_file(target.join("stale.txt"), b"keep-me-intact");

    let ensure_policy =
        MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Keep,
        });
    let best_effort_policy =
        MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::BestEffortShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Keep,
        });

    // 1. Live sync rejects both VerifyRepairedShared and BestEffortShared before any mutation.
    for (tag, policy) in [
        ("ensure", ensure_policy),
        ("best_effort", best_effort_policy),
    ] {
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            policy,
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkRequired,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert!(
            matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
            "{tag}"
        );
        let err = report.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary error");
        assert_eq!(err.kind, EffectErrorKind::Unsupported, "{tag}");
        assert_eq!(err.stage, "sharing", "{tag}");
        assert_eq!(err.disposition, FailureDisposition::PreRetirement, "{tag}");
        assert_eq!(report.lanes[0].accounting.sharing(), None, "{tag}");
    }
    assert!(
        !target.join("fresh.txt").exists(),
        "fresh file must not be created"
    );
    assert_eq!(fs::read(target.join("changed.txt")).unwrap(), b"target-old");
    assert_eq!(
        fs::read(target.join("stale.txt")).unwrap(),
        b"keep-me-intact"
    );

    // 2. Previews (both omitted CopyPolicy and explicit ReflinkRequired) reject with Unsupported.
    let mut walker = Walker::bind_roots(
        ObserveAll::including_one_sided(),
        &donor,
        vec![LaneSpec::new(&target)],
    )
    .unwrap();
    while let Some(step) = walker.next_step().unwrap() {
        if let Step::Group(mut visit) = step {
            {
                let lane = visit.lane_mut(0).unwrap();
                let err_none = SelectionBuilder::preview(lane, &ensure_policy).unwrap_err();
                assert_eq!(err_none.kind, EffectErrorKind::Unsupported);
                assert_eq!(err_none.stage, "sharing");
            }
            {
                let lane = visit.lane_mut(0).unwrap();
                let err_req = SelectionBuilder::preview_with_options(
                    lane,
                    &ensure_policy,
                    XattrSyncPolicy::Disabled,
                    Some(CopyPolicy::ReflinkRequired),
                )
                .unwrap_err();
                assert_eq!(err_req.kind, EffectErrorKind::Unsupported);
                assert_eq!(err_req.stage, "sharing");
            }
            {
                let lane = visit.lane_mut(0).unwrap();
                let disabled_preview =
                    SelectionBuilder::preview(lane, &MirrorEffectPolicy::default()).unwrap();
                assert_eq!(
                    disabled_preview.sharing_validation,
                    SharingValidation::Disabled
                );
            }
            visit.commit_default();
        }
    }

    // 3. Positive control: SharingPolicy::Disabled still runs cleanly without file-comparison.
    let disabled_report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target,
            ScopeOptions {
                copy_policy: CopyPolicy::Copy,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(disabled_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target.join("fresh.txt")).unwrap(), b"brand-new");
    assert_eq!(fs::read(target.join("changed.txt")).unwrap(), b"donor-new");
    assert!(!target.join("stale.txt").exists());
}

/// Wave 3 Part 2: When `file-comparison` is enabled, preview discloses `ConditionalCopyPolicy`
/// when execution `CopyPolicy` is omitted, `Ready` when `ReflinkRequired` is supplied, rejects
/// non-`ReflinkRequired` copy policies, and `select_equal_file_sharing` handles disabled/symlink/equal
/// slots consistently.
#[cfg(all(target_os = "linux", feature = "file-comparison"))]
#[test]
fn w3_sharing_preview_conditional_status_and_shared_equal_file_decision_helper() {
    use diff_dirs_transfer_sync::{
        EqualFileSharingDecision, SharingPolicy, SharingValidation, UnknownSharingAction,
        XattrSyncPolicy, pair_sharing_backend_available,
    };
    use std::os::unix::fs::symlink;
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime};

    assert!(pair_sharing_backend_available());

    let s = Scratch::new("w3-sharing-preview-and-helper");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    fs::create_dir(&target).unwrap();
    write_file(donor.join("same.bin"), b"equal-payload-bytes");
    write_file(target.join("same.bin"), b"equal-payload-bytes");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    fs::File::options()
        .write(true)
        .open(donor.join("same.bin"))
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    fs::File::options()
        .write(true)
        .open(target.join("same.bin"))
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    symlink("same.bin", donor.join("link")).unwrap();
    symlink("same.bin", target.join("link")).unwrap();

    let ensure = SharingPolicy::VerifyRepairedShared {
        require_private_inode: true,
        on_unknown: UnknownSharingAction::Keep,
    };
    let ensure_policy = MirrorEffectPolicy::default().with_sharing_policy(ensure);
    let disabled_policy = MirrorEffectPolicy::default();

    struct ProbeRecorderPolicy {
        sharing_policy: SharingPolicy,
        recorded: Mutex<Vec<(String, EqualFileSharingDecision)>>,
    }
    impl EffectPolicy<()> for ProbeRecorderPolicy {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            builder.validate_sharing_policy(self.sharing_policy, false)?;
            for idx in 0..builder.len() {
                let name = builder.entry(idx).name.to_string_lossy().into_owned();
                let dec = builder.select_equal_file_sharing(
                    idx,
                    self.sharing_policy,
                    ReplaceMode::DirectReplace,
                )?;
                self.recorded.lock().unwrap().push((name, dec));
                if dec.renew_reason().is_none() {
                    builder.keep(idx)?;
                }
            }
            Ok(())
        }
    }

    let mut walker = Walker::bind_roots(
        ObserveAll::paired_only(),
        &donor,
        vec![LaneSpec::new(&target)],
    )
    .unwrap();
    while let Some(step) = walker.next_step().unwrap() {
        if let Step::Group(mut visit) = step {
            if visit.relative().as_os_str().is_empty() {
                // 1. Omitted copy_policy -> ConditionalCopyPolicy.
                {
                    let lane = visit.lane_mut(0).unwrap();
                    let prev = SelectionBuilder::preview(lane, &ensure_policy).unwrap();
                    assert_eq!(
                        prev.sharing_validation,
                        SharingValidation::ConditionalCopyPolicy
                    );
                    assert!(prev.sharing_validation.is_conditional());
                    assert!(prev.sharing_validation.conditional_note().is_some());
                }
                // 2. Explicit ReflinkRequired -> Ready.
                {
                    let lane = visit.lane_mut(0).unwrap();
                    let prev = SelectionBuilder::preview_with_options(
                        lane,
                        &ensure_policy,
                        XattrSyncPolicy::Disabled,
                        Some(CopyPolicy::ReflinkRequired),
                    )
                    .unwrap();
                    assert_eq!(prev.sharing_validation, SharingValidation::Ready);
                    assert!(!prev.sharing_validation.is_conditional());
                }
                // 3. Non-ReflinkRequired copy policies -> InvalidChoice in preview too.
                for bad_cp in [CopyPolicy::Copy, CopyPolicy::ReflinkOrCopy] {
                    let lane = visit.lane_mut(0).unwrap();
                    let err = SelectionBuilder::preview_with_options(
                        lane,
                        &ensure_policy,
                        XattrSyncPolicy::Disabled,
                        Some(bad_cp),
                    )
                    .unwrap_err();
                    assert_eq!(err.kind, EffectErrorKind::InvalidChoice, "{bad_cp:?}");
                }
                // 4. Disabled sharing -> Disabled validation and Disabled decision on all slots.
                {
                    let lane = visit.lane_mut(0).unwrap();
                    let prev = SelectionBuilder::preview(lane, &disabled_policy).unwrap();
                    assert_eq!(prev.sharing_validation, SharingValidation::Disabled);
                }
                {
                    let rec = ProbeRecorderPolicy {
                        sharing_policy: SharingPolicy::Disabled,
                        recorded: Mutex::new(Vec::new()),
                    };
                    let lane = visit.lane_mut(0).unwrap();
                    SelectionBuilder::preview(lane, &rec).unwrap();
                    let rows = rec.recorded.into_inner().unwrap();
                    assert!(
                        rows.iter()
                            .all(|(_, d)| *d == EqualFileSharingDecision::Disabled)
                    );
                }
                // 5. Symlink slot returns NotApplicable under VerifyRepairedShared without probing.
                {
                    let rec = ProbeRecorderPolicy {
                        sharing_policy: ensure,
                        recorded: Mutex::new(Vec::new()),
                    };
                    let lane = visit.lane_mut(0).unwrap();
                    let _ = SelectionBuilder::preview_with_options(
                        lane,
                        &rec,
                        XattrSyncPolicy::Disabled,
                        Some(CopyPolicy::ReflinkRequired),
                    );
                    let rows = rec.recorded.into_inner().unwrap();
                    let link_row = rows.iter().find(|(n, _)| n == "link");
                    assert_eq!(
                        link_row.map(|(_, d)| *d),
                        Some(EqualFileSharingDecision::NotApplicable)
                    );
                }
            }
            visit.commit_default();
        }
    }
}

// ============================================================================
// Wave 1 Assignment C: One answer across read, write, snapshot and resume
// ============================================================================

/// Wave 1 C.1 (Assessment): Read-only and writer lanes MUST agree on narrowed-focus
/// partiality (`last_coverage == Partial`, `observed.scoped == true`, `observed.is_clean() == false`),
/// fold `topmost_divergent` / `changed_dirs` identically, report the actual comparison recipe
/// identity (or withhold it when mixed), and a full physical control must find `docs/local`.
#[test]
fn w1c_assessment_read_only_writer_parity_recipe_identity_and_physical_control() {
    use diff_dirs_tree_inspect::{DeclaredDirectory, FocusedEntry, StatChecks};
    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime};

    let s = Scratch::new("w1c-assessment-parity");
    let donor = s.path("donor");
    let target_w = s.path("target_writer");
    let target_ro = s.path("target_ro");
    let target_ctrl = s.path("target_ctrl");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);

    for root in [&donor, &target_w, &target_ro, &target_ctrl] {
        write_file(root.join("docs/a"), b"same-a");
        write_file(root.join("zzz/z"), b"same-z");
        for rel in ["docs/a", "zzz/z"] {
            fs::File::options()
                .write(true)
                .open(root.join(rel))
                .unwrap()
                .set_modified(mtime)
                .unwrap();
        }
    }
    for root in [&target_w, &target_ro, &target_ctrl] {
        write_file(root.join("docs/local"), b"extra-local-only");
    }

    let mut manifest = BTreeMap::new();
    manifest.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
    manifest.insert(
        PathBuf::from("docs"),
        DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", true, true)]),
    );

    let size_only_recipe = ComparisonRecipe::stat(StatChecks::SIZE);
    let mut cfg = SyncStreamConfig::default().with_collect_observed_summary(true);
    cfg.walker.input = DirectoryInput::manifest(manifest);

    // 1. Writer lane and ReadOnly lane share ONE narrowed walk: BOTH must report partial coverage,
    //    `scoped == true`, `is_clean() == false`, and actual `size_only_recipe.identity()`.
    let report = SyncStream::bind(
        ObserveAll::including_one_sided().with_recipe(size_only_recipe),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(&target_w, ScopeOptions::default()),
            StreamLaneSpec::read_only(&target_ro),
        ],
        cfg,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    for (idx, label) in [(0, "writer"), (1, "read_only")] {
        let lane = &report.lanes[idx];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "{label}");
        assert_eq!(
            lane.last_coverage,
            Some(Coverage::Partial { pruned_children: 0 }),
            "{label} must preserve partial coverage under narrowed docs/"
        );
        let obs = lane
            .observed
            .as_ref()
            .expect("observed summary must be present");
        assert!(
            obs.scoped,
            "{label} must mark observed.scoped = true under narrowed focus"
        );
        assert!(
            !obs.is_complete(),
            "{label} partial scan cannot be complete"
        );
        assert!(
            !obs.is_clean(),
            "{label} partial scan cannot be certified clean"
        );
        assert_eq!(
            obs.comparator.as_ref(),
            Some(&size_only_recipe.identity()),
            "{label} must report the actual selected recipe identity (not hardcoded stat-key)"
        );
    }
    assert!(
        target_w.join("docs/local").exists(),
        "narrowed writer must leave docs/local intact"
    );
    assert!(
        target_ro.join("docs/local").exists(),
        "read-only lane must leave docs/local intact"
    );

    // 2. Full physical positive control: BOTH writer and read-only lanes find `docs/local`,
    //    report `Coverage::Complete`, `scoped == false`, `different == 1`, and identical
    //    `topmost_divergent` + `changed_dirs`!
    let target_ctrl_ro = s.path("target_ctrl_ro");
    write_file(target_ctrl_ro.join("docs/a"), b"same-a");
    write_file(target_ctrl_ro.join("zzz/z"), b"same-z");
    write_file(target_ctrl_ro.join("docs/local"), b"extra-local-only");
    for rel in ["docs/a", "zzz/z"] {
        fs::File::options()
            .write(true)
            .open(target_ctrl_ro.join(rel))
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }

    let ctrl_report = SyncStream::bind(
        ObserveAll::including_one_sided().with_recipe(size_only_recipe),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(&target_ctrl, ScopeOptions::default()),
            StreamLaneSpec::read_only(&target_ctrl_ro),
        ],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    for (idx, label) in [(0, "ctrl_writer"), (1, "ctrl_read_only")] {
        let lane = &ctrl_report.lanes[idx];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "{label}");
        assert_eq!(lane.last_coverage, Some(Coverage::Complete), "{label}");
        let obs = lane.observed.as_ref().expect("observed summary");
        assert!(!obs.scoped, "{label} full physical walk is unscoped");
        assert!(obs.is_complete(), "{label} full physical walk is complete");
        assert!(!obs.is_clean(), "{label} must detect docs/local difference");
        assert_eq!(obs.different, 1, "{label} must count docs/local");
        assert_eq!(
            obs.counts.files.removed, 1,
            "{label} must count docs/local removal"
        );
        assert_eq!(
            obs.topmost_divergent,
            vec![PathBuf::from("docs")],
            "{label} topmost_divergent"
        );
        assert_eq!(
            obs.changed_dirs,
            vec![PathBuf::from("docs"), PathBuf::new()],
            "{label} changed_dirs parity"
        );
        assert_eq!(
            obs.comparator.as_ref(),
            Some(&size_only_recipe.identity()),
            "{label}"
        );
    }
    assert!(
        !target_ctrl.join("docs/local").exists(),
        "full physical mirror removes docs/local"
    );
    assert!(
        target_ctrl_ro.join("docs/local").exists(),
        "read-only control does not mutate disk"
    );

    // 3. Mixed recipes across entries MUST withhold a single `observed.comparator` (`None`).
    struct MixedRecipeObs;
    impl ObservationPolicy for MixedRecipeObs {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::paired_only().bind_root(root)
        }
        fn shape(
            &self,
            _ctx: &(),
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            let recipe = if input.name == "a" {
                ComparisonRecipe::stat(StatChecks::SIZE)
            } else {
                ComparisonRecipe::stat_key()
            };
            let mut d = ShapeDecision::compare(recipe, SideDemands::default());
            if matches!(
                input.source_kind,
                SourceObservation::Observed(Available::Present(Kind::Directory))
            ) && input.target_kind == Available::Present(Kind::Directory)
            {
                d = d.with_descent(Sides::BOTH, ());
            }
            Ok(d)
        }
    }

    let mixed_target = s.path("mixed_target");
    write_file(mixed_target.join("docs/a"), b"same-a");
    write_file(mixed_target.join("zzz/z"), b"same-z");
    for rel in ["docs/a", "zzz/z"] {
        fs::File::options()
            .write(true)
            .open(mixed_target.join(rel))
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }

    let mixed_report = SyncStream::bind(
        MixedRecipeObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::read_only(&mixed_target)],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let mixed_obs = mixed_report.lanes[0]
        .observed
        .as_ref()
        .expect("mixed observed");
    assert_eq!(
        mixed_obs.comparator, None,
        "mixed comparison recipes across entries must withhold a single comparator identity"
    );
}

#[cfg(feature = "file-comparison")]
#[test]
fn w1c_assessment_exact_bytes_reports_exact_recipe_identity_and_detects_same_stat_diff() {
    use diff_dirs_tree_inspect::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime};

    let s = Scratch::new("w1c-assessment-exact-bytes");
    let donor = s.path("donor");
    let target_w = s.path("target_w");
    let target_ro = s.path("target_ro");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);

    // Equal size + equal mtime, identical `docs/a` and `zzz/z`; target has `docs/local`.
    for root in [&donor, &target_w, &target_ro] {
        write_file(root.join("docs/a"), b"same-a");
        write_file(root.join("zzz/z"), b"same-z");
        for rel in ["docs/a", "zzz/z"] {
            fs::File::options()
                .write(true)
                .open(root.join(rel))
                .unwrap()
                .set_modified(mtime)
                .unwrap();
        }
    }
    write_file(target_w.join("docs/local"), b"local");
    write_file(target_ro.join("docs/local"), b"local");

    let mut manifest = BTreeMap::new();
    manifest.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
    manifest.insert(
        PathBuf::from("docs"),
        DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", true, true)]),
    );
    let mut cfg = SyncStreamConfig::default().with_collect_observed_summary(true);
    cfg.walker.input = DirectoryInput::manifest(manifest);

    let report = SyncStream::bind(
        ObserveAll::including_one_sided().with_recipe(ComparisonRecipe::exact_bytes()),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(&target_w, ScopeOptions::default()),
            StreamLaneSpec::read_only(&target_ro),
        ],
        cfg,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    for (idx, label) in [(0, "writer"), (1, "read_only")] {
        let lane = &report.lanes[idx];
        assert_eq!(
            lane.last_coverage,
            Some(Coverage::Partial { pruned_children: 0 }),
            "{label}"
        );
        let obs = lane.observed.as_ref().expect("observed");
        assert!(
            !obs.is_clean(),
            "{label} narrowed exact_bytes walk cannot claim clean"
        );
        assert_eq!(
            obs.comparator.as_ref(),
            Some(&ComparisonRecipe::exact_bytes().identity()),
            "{label} must report exact_bytes recipe identity, never diff-dirs.stat-key"
        );
    }

    // Equal-size, equal-mtime different bytes ("one" vs "two"): exact_bytes detects & replaces.
    let donor_diff = s.path("donor_diff");
    let target_diff = s.path("target_diff");
    write_file(donor_diff.join("f"), b"one");
    write_file(target_diff.join("f"), b"two");
    for p in [donor_diff.join("f"), target_diff.join("f")] {
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }
    let diff_report = SyncStream::bind(
        ObserveAll::including_one_sided().with_recipe(ComparisonRecipe::exact_bytes()),
        MirrorEffectPolicy::default(),
        &donor_diff,
        vec![StreamLaneSpec::writer(
            &target_diff,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let diff_obs = diff_report.lanes[0].observed.as_ref().expect("observed");
    assert_eq!(
        diff_obs.comparator.as_ref(),
        Some(&ComparisonRecipe::exact_bytes().identity())
    );
    assert_eq!(diff_obs.different, 1);
    assert_eq!(fs::read(target_diff.join("f")).unwrap(), b"one");
}

/// Wave 1 C.2a (Obligations — unrequested vs absent vs unassessed on either side):
/// Both `endpoint("a", true, false)` (target unrequested) and `endpoint("a", false, true)`
/// (source unrequested) MUST classify as `Comparison::NotAssessed` with zero `files.added`/
/// `removed`, zero writes, and `is_clean() == false`; positive control `endpoint("a", true, true)`
/// assesses equality cleanly.
#[test]
fn w1c_obligations_unrequested_side_is_not_assessed_on_both_permutations() {
    use diff_dirs_tree_inspect::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime};

    let s = Scratch::new("w1c-unrequested-both-sides");
    let donor = s.path("donor");
    let target = s.path("target");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    write_file(donor.join("a"), b"identical-body");
    write_file(target.join("a"), b"identical-body");
    for p in [donor.join("a"), target.join("a")] {
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }

    for (label, src_req, tgt_req) in [
        ("source_only_req", true, false),
        ("target_only_req", false, true),
    ] {
        let mut manifest = BTreeMap::new();
        manifest.insert(
            PathBuf::new(),
            DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", src_req, tgt_req)]),
        );
        let mut cfg = SyncStreamConfig::default().with_collect_observed_summary(true);
        cfg.walker.input = DirectoryInput::manifest(manifest);

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(&target, ScopeOptions::default()),
                StreamLaneSpec::read_only(&target),
            ],
            SyncStreamConfig {
                allow_overlapping_roots: true,
                ..cfg
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        for (lane_idx, mode_lbl) in [(0, "writer"), (1, "read_only")] {
            let lane = &report.lanes[lane_idx];
            assert_eq!(lane.outcome, LaneOutcome::Completed, "{label}/{mode_lbl}");
            assert_eq!(
                lane.accounting.visible_completed, 0,
                "{label}/{mode_lbl} must perform 0 writes"
            );
            let obs = lane.observed.as_ref().expect("observed summary");
            assert_eq!(
                obs.not_assessed, 1,
                "{label}/{mode_lbl} must record NotAssessed"
            );
            assert_eq!(
                obs.different, 0,
                "{label}/{mode_lbl} must not classify unrequested side as Different"
            );
            assert_eq!(
                obs.equal, 0,
                "{label}/{mode_lbl} must not classify unrequested side as Equal"
            );
            assert_eq!(
                obs.counts.files.added, 0,
                "{label}/{mode_lbl} must report 0 added files"
            );
            assert_eq!(
                obs.counts.files.removed, 0,
                "{label}/{mode_lbl} must report 0 removed files"
            );
            assert!(!obs.is_complete(), "{label}/{mode_lbl}");
            assert!(!obs.is_clean(), "{label}/{mode_lbl}");
        }
        assert_eq!(fs::read(target.join("a")).unwrap(), b"identical-body");
    }

    // Positive control: `endpoint("a", true, true)` observes both sides and assesses `Equal`.
    let mut manifest_both = BTreeMap::new();
    manifest_both.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", true, true)]),
    );
    let mut cfg_both = SyncStreamConfig::default().with_collect_observed_summary(true);
    cfg_both.walker.input = DirectoryInput::manifest(manifest_both);
    let ctrl = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::read_only(&target)],
        cfg_both,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let ctrl_obs = ctrl.lanes[0].observed.as_ref().expect("ctrl observed");
    assert_eq!(ctrl_obs.equal, 1);
    assert_eq!(ctrl_obs.not_assessed, 0);
    assert_eq!(ctrl_obs.different, 0);
}

/// Wave 1 C.2b (Obligations — peer-only classification/preview parity & bind guard):
/// - `Walker::bind_peers_with_config` under BOTH `TargetCensus` and `Physical` MUST classify
///   donor as `NotRequested`, comparison as `NotAssessed`, and yield an empty `SelectionBuilder::preview`
///   under `MirrorEffectPolicy` (never fabricating `PlannedAction::RemoveLeaf`).
/// - A custom `ObservationPolicy` admitting a `TARGET_ONLY` `WriteOperation::Mirror` writer MUST
///   fail `SyncStream::bind`, whereas `WriteOperation::Clear` with `TARGET_ONLY` succeeds.
#[test]
fn w1c_obligations_peer_only_preview_never_removes_and_target_only_mirror_fails_bind() {
    use diff_dirs_tree_compare::{LaneSpec, Step, Walker};

    let s = Scratch::new("w1c-peer-preview-and-bind");
    let peer = s.path("peer");
    write_file(peer.join("a"), b"peer-file");

    struct PeerObs;
    impl ObservationPolicy for PeerObs {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            assert!(root.is_peer_only());
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::TARGET_ONLY,
            })
        }
        fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(c, i)
        }
    }

    for input in [DirectoryInput::TargetCensus, DirectoryInput::Physical] {
        let mut w = Walker::bind_peers_with_config(
            PeerObs,
            vec![LaneSpec::new(&peer)],
            WalkerConfig {
                input: input.clone(),
                ..WalkerConfig::default()
            },
        )
        .unwrap();
        let mut saw_a = false;
        while let Some(step) = w.next_step().unwrap() {
            if let Step::Group(mut visit) = step {
                {
                    let obs = visit.lane(0).expect("peer lane 0");
                    for entry in obs.entries() {
                        if entry.name == "a" {
                            saw_a = true;
                            assert_eq!(
                                entry.source_kind(),
                                SourceObservation::NotRequested,
                                "peer-only {input:?} must keep donor NotRequested"
                            );
                            assert_eq!(
                                entry.comparison,
                                Comparison::NotAssessed,
                                "peer-only {input:?} must keep comparison NotAssessed"
                            );
                        }
                    }
                }
                {
                    let enrichable = visit.lane_mut(0).expect("peer lane 0 mut");
                    let preview =
                        SelectionBuilder::preview(enrichable, &MirrorEffectPolicy::default())
                            .unwrap();
                    assert!(
                        preview.ops.is_empty(),
                        "peer-only {input:?} preview must NEVER fabricate RemoveLeaf, got {:?}",
                        preview.ops
                    );
                }
                visit.try_commit_default().unwrap();
            }
        }
        assert!(saw_a, "must observe peer file `a` under {input:?}");
    }
    assert!(
        peer.join("a").exists(),
        "peer preview must never mutate disk"
    );

    // Pin the bind guard: a custom `ObservationPolicy` admitting `Sides::TARGET_ONLY` for a
    // `WriteOperation::Mirror` writer MUST fail `SyncStream::bind`!
    struct TargetOnlyObs;
    impl ObservationPolicy for TargetOnlyObs {
        type Context = ();
        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::TARGET_ONLY,
            })
        }
        fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(c, i)
        }
    }

    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    write_file(target.join("keep.txt"), b"keep");

    let mirror_bind_err = match SyncStream::bind(
        TargetOnlyObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    ) {
        Ok(_) => panic!("TARGET_ONLY mirror writer MUST fail SyncStream::bind"),
        Err(err) => err,
    };
    assert!(
        mirror_bind_err
            .to_string()
            .contains("without observing donor root"),
        "unexpected bind error: {mirror_bind_err}"
    );
    assert!(
        target.join("keep.txt").exists(),
        "failed bind must leave target intact"
    );

    // Positive control: explicit `WriteOperation::Clear` with `TARGET_ONLY` succeeds bind.
    let clear_bind = SyncStream::bind(
        TargetOnlyObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::clear(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    );
    assert!(
        clear_bind.is_ok(),
        "explicit Clear with TARGET_ONLY must succeed bind"
    );
}

/// Wave 1 C.2c (Obligations — missing donor prefix with requested descendants):
/// When `lost` is a `RouteOnly` directory absent on the donor yet existing on the target,
/// and `lost/old` was requested in the manifest, mirror MUST refuse instead of silently
/// earning satisfaction — leaving `lost/`, `lost/local`, and `lost/old` intact.
/// Positive controls verify paired routes and lazy creation on missing targets still work.
#[test]
fn w1c_obligations_missing_donor_route_prefix_refuses_unanswered_child_while_controls_succeed() {
    use diff_dirs_tree_inspect::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    let s = Scratch::new("w1c-missing-donor-route");

    // 1. Regression: `S/lost` absent, `T/lost/old` + `T/lost/local` exist, `"lost" -> Focused([endpoint("old")])`.
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir(&donor).unwrap();
    write_file(target.join("lost/old"), b"requested-child");
    write_file(target.join("lost/local"), b"unlisted-sibling");

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("lost", true, true)]),
    );
    manifest.insert(
        PathBuf::from("lost"),
        DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("old", true, true)]),
    );
    let mut cfg = SyncStreamConfig::default();
    cfg.walker.input = DirectoryInput::manifest(manifest);

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        cfg,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let lane = &report.lanes[0];
    assert!(
        matches!(lane.outcome, LaneOutcome::Failed { .. }),
        "missing donor prefix with requested `lost/old` must NOT silently succeed: {lane:?}"
    );
    assert_eq!(
        lane.primary_effect_error.as_ref().map(|e| &e.kind),
        Some(&EffectErrorKind::Refused)
    );
    assert!(
        !lane.accounting.policy.satisfied,
        "unanswered child cannot earn satisfaction"
    );
    assert!(
        target.join("lost").is_dir(),
        "target container lost/ must stay intact"
    );
    assert_eq!(
        fs::read(target.join("lost/local")).unwrap(),
        b"unlisted-sibling"
    );
    assert_eq!(
        fs::read(target.join("lost/old")).unwrap(),
        b"requested-child"
    );

    // 2. Control A: empty manifest under `lost` (no requested descendants) keeps `lost/` intact and succeeds.
    let mut empty_manifest = BTreeMap::new();
    empty_manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("lost", true, true)]),
    );
    empty_manifest.insert(
        PathBuf::from("lost"),
        DeclaredDirectory::Focused(Vec::new()),
    );
    let mut empty_cfg = SyncStreamConfig::default();
    empty_cfg.walker.input = DirectoryInput::manifest(empty_manifest);
    let empty_rep = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        empty_cfg,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(empty_rep.lanes[0].outcome, LaneOutcome::Completed);
    assert!(empty_rep.lanes[0].accounting.policy.satisfied);
    assert!(target.join("lost/local").exists());

    // 3. Control B: paired route (`S/paired/a` and `T/paired/local`) updates `a` and preserves `local`.
    let donor_p = s.path("donor_paired");
    let target_p = s.path("target_paired");
    write_file(donor_p.join("paired/a"), b"updated-a");
    write_file(target_p.join("paired/local"), b"keep-local");
    let mut paired_manifest = BTreeMap::new();
    paired_manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("paired", true, true)]),
    );
    paired_manifest.insert(
        PathBuf::from("paired"),
        DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", true, true)]),
    );
    let mut paired_cfg = SyncStreamConfig::default();
    paired_cfg.walker.input = DirectoryInput::manifest(paired_manifest);
    let paired_rep = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor_p,
        vec![StreamLaneSpec::writer(&target_p, ScopeOptions::default())],
        paired_cfg,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(paired_rep.lanes[0].outcome, LaneOutcome::Completed);
    assert!(paired_rep.lanes[0].accounting.policy.satisfied);
    assert_eq!(fs::read(target_p.join("paired/a")).unwrap(), b"updated-a");
    assert_eq!(
        fs::read(target_p.join("paired/local")).unwrap(),
        b"keep-local"
    );

    // 4. Control C: lazy creation on missing target (`S/lazy/a`, `T` empty) materializes `lazy/a`.
    let donor_l = s.path("donor_lazy");
    let target_l = s.path("target_lazy");
    write_file(donor_l.join("lazy/a"), b"lazy-payload");
    fs::create_dir(&target_l).unwrap();
    let mut lazy_manifest = BTreeMap::new();
    lazy_manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("lazy", true, true)]),
    );
    lazy_manifest.insert(
        PathBuf::from("lazy"),
        DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", true, true)]),
    );
    let mut lazy_cfg = SyncStreamConfig::default();
    lazy_cfg.walker.input = DirectoryInput::manifest(lazy_manifest);
    let lazy_rep = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor_l,
        vec![StreamLaneSpec::writer(&target_l, ScopeOptions::default())],
        lazy_cfg,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(lazy_rep.lanes[0].outcome, LaneOutcome::Completed);
    assert!(lazy_rep.lanes[0].accounting.policy.satisfied);
    assert_eq!(fs::read(target_l.join("lazy/a")).unwrap(), b"lazy-payload");
    assert_eq!(lazy_rep.lanes[0].accounting.lazy_ancestors_materialized, 1);
}

/// Wave 1 C.2d (Obligations — caller-abandoned required work vs intentional policy exclusion):
/// Explicitly pruning pending required children via `prune_pending_children` MUST record
/// `caller_pruned_children > 0` separately from `policy.excluded` and set `policy.satisfied == false`,
/// whereas intentional policy exclusion via `ObservationPolicy::names()` records `policy.excluded > 0`,
/// `caller_pruned_children == 0`, and still earns `policy.satisfied == true`.
#[test]
fn w1c_obligations_caller_abandoned_prune_withholds_satisfaction_while_policy_exclusion_satisfies()
{
    let s = Scratch::new("w1c-abandoned-vs-excluded");
    let donor = s.path("donor");
    let target_abandoned = s.path("target_abandoned");
    let target_excluded = s.path("target_excluded");
    write_file(donor.join("root.txt"), b"root");
    write_file(donor.join("required/item.txt"), b"must-copy");
    fs::create_dir(&target_abandoned).unwrap();
    fs::create_dir(&target_excluded).unwrap();

    // 1. Caller abandons `required/` via `prune_pending_children(0)` -> NOT satisfied!
    let mut stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_abandoned,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap();
    assert!(stream.step_once().unwrap()); // Root visited, `required` queued
    assert_eq!(stream.prune_pending_children(0), 1);

    let mid = stream.report_snapshot();
    assert_eq!(mid.lanes[0].accounting.caller_pruned_children, 1);
    assert_eq!(mid.lanes[0].accounting.policy.excluded, 0);
    assert!(!mid.lanes[0].accounting.policy.satisfied);

    let rep_abandoned = stream.run_to_completion().unwrap();
    let la = &rep_abandoned.lanes[0];
    assert_eq!(la.outcome, LaneOutcome::Completed);
    assert_eq!(
        la.last_coverage,
        Some(Coverage::Partial { pruned_children: 1 })
    );
    assert_eq!(
        la.accounting.caller_pruned_children, 1,
        "abandoned required work must be counted in caller_pruned_children"
    );
    assert_eq!(
        la.accounting.policy.excluded, 0,
        "caller abandonment must NOT be conflated with policy.excluded"
    );
    assert!(
        !la.accounting.policy.satisfied,
        "caller-abandoned required work must NOT silently earn policy.satisfied"
    );
    assert!(!la.observed.as_ref().unwrap().is_clean());
    assert!(!target_abandoned.join("required").exists());

    // 2. Positive control: intentional policy exclusion via `ObservationPolicy::names()` earns satisfaction!
    struct ExcludeRequiredObs;
    impl ObservationPolicy for ExcludeRequiredObs {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }
        fn names(
            &self,
            _ctx: &(),
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if name == "required" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }
        fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            ObserveAll::including_one_sided().shape(c, i)
        }
    }

    let rep_excluded = SyncStream::bind(
        ExcludeRequiredObs,
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_excluded,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let le = &rep_excluded.lanes[0];
    assert_eq!(le.outcome, LaneOutcome::Completed);
    assert_eq!(
        le.last_coverage,
        Some(Coverage::Partial { pruned_children: 1 })
    );
    assert_eq!(
        le.accounting.policy.excluded, 1,
        "policy exclusion increments policy.excluded"
    );
    assert_eq!(
        le.accounting.caller_pruned_children, 0,
        "policy exclusion has 0 caller-abandoned children"
    );
    assert!(
        le.accounting.policy.satisfied,
        "intentional policy exclusion may still satisfy a scoped job"
    );
    assert!(!le.observed.as_ref().unwrap().is_clean());
    assert!(!target_excluded.join("required").exists());
}

/// Wave 1 C.3a (Snapshots — settled deferred finish failure):
/// After an injected Tier 2 wrapper cleanup failure on `RequirePrivate` root finish,
/// TWO immediate `report_snapshot()` calls right after the root-finish `step_once()` AND
/// the terminal drained `into_report()` MUST all agree on BOTH failure (`LaneOutcome::Failed`,
/// `policy.satisfied == false`, `primary_effect_error`) AND visible credit (`published_roots == 1`,
/// `visible_completed`, `progress`). Also verifies non-root finish failure settles immediately
/// while unwinding open ancestors via `Step::Cleanup`.
#[cfg(unix)]
#[test]
fn w1c_snapshots_settle_finish_failure_immediately_and_agree_with_terminal_drain() {
    let s = Scratch::new("w1c-snapshot-settled-finish-fail");

    // 1. Absent target root (`CreateOnly`, `RequirePrivate` Tier 2 wrapper under 0755 parent),
    //    one donor file `a.txt`, injected wrapper cleanup error on `""`.
    let donor = s.path("donor");
    write_file(donor.join("a.txt"), b"published-body");
    let parent = s.path("parent_0755");
    fs::create_dir(&parent).unwrap();
    set_mode(&parent, 0o755);
    let target = parent.join("new_root");

    let faults = StreamFaults::new();
    faults.inject_wrapper_cleanup_error("", "injected root wrapper rmdir failure");

    let mut stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::create_only(
            &target,
            ScopeOptions {
                publication: PublicationPolicy::RequirePrivate,
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Step 1: root group stages root dir + `a.txt`.
    assert!(stream.step_once().unwrap());
    // Step 2: root finish publishes `new_root` atomically, then fails wrapper cleanup!
    assert!(stream.step_once().unwrap());
    assert_eq!(fs::read(target.join("a.txt")).unwrap(), b"published-body");

    // Two immediate snapshots right after the failing root finish step:
    let snap1 = stream.report_snapshot();
    let snap2 = stream.report_snapshot();
    // Drain remaining steps and collect terminal report:
    while stream.step_once().unwrap() {}
    let terminal = stream.into_report();

    for (label, rep) in [
        ("snap1", &snap1),
        ("snap2", &snap2),
        ("terminal", &terminal),
    ] {
        let l = &rep.lanes[0];
        match &l.outcome {
            LaneOutcome::Failed {
                primary,
                visible_completed,
                ..
            } => {
                assert_eq!(primary.stage, "remove_private_wrapper", "{label}");
                assert_eq!(*visible_completed, 2, "{label}: root + a.txt");
            }
            other => panic!("{label}: expected settled Failed outcome immediately, got {other:?}"),
        }
        assert_eq!(
            l.primary_effect_error.as_ref().map(|e| e.stage),
            Some("remove_private_wrapper"),
            "{label}"
        );
        assert!(
            !l.accounting.policy.satisfied,
            "{label}: failed finish cannot be satisfied"
        );
        assert_eq!(l.accounting.published_roots, 1, "{label}");
        assert_eq!(l.accounting.visible_completed, 2, "{label}");
        assert_eq!(l.accounting.local_completed, 2, "{label}");
        assert_eq!(l.accounting.provisional_completed, 0, "{label}");
        assert_eq!(l.accounting.progress.directories_created, 1, "{label}");
        assert_eq!(l.accounting.progress.files_copied, 1, "{label}");
    }
    assert_no_stage_artifacts(&parent);

    // 2. Non-root finish failure control: `sub/` fails wrapper cleanup under existing 0755 root;
    //    immediate snapshot sees `Failed` + `published_roots == 1`, stream stays pinned until
    //    parent root unwinds via `Step::Cleanup`.
    let donor2 = s.path("donor_nested");
    let target2 = s.path("target_nested");
    write_file(donor2.join("sub/x.txt"), b"nested-body");
    fs::create_dir(&target2).unwrap();
    set_mode(&target2, 0o755);
    let faults2 = StreamFaults::new();
    faults2.inject_wrapper_cleanup_error("sub", "injected nested wrapper rmdir failure");

    let mut stream2 = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor2,
        vec![StreamLaneSpec::writer(
            &target2,
            ScopeOptions {
                publication: PublicationPolicy::RequirePrivate,
                faults: faults2,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap();

    assert!(stream2.step_once().unwrap()); // root group
    assert!(stream2.step_once().unwrap()); // sub group
    assert!(stream2.step_once().unwrap()); // sub finish (publishes sub, fails wrapper cleanup)

    let mid = stream2.report_snapshot();
    assert!(matches!(mid.lanes[0].outcome, LaneOutcome::Failed { .. }));
    assert!(!mid.lanes[0].accounting.policy.satisfied);
    assert_eq!(mid.lanes[0].accounting.published_roots, 1);
    assert!(
        stream2.is_pinned(),
        "open parent frame must still unwind via Step::Cleanup"
    );

    while stream2.step_once().unwrap() {}
    let term2 = stream2.into_report();
    assert!(matches!(term2.lanes[0].outcome, LaneOutcome::Failed { .. }));
    assert!(!term2.lanes[0].accounting.policy.satisfied);
    assert_eq!(term2.lanes[0].accounting.published_roots, 1);
    assert_eq!(
        term2.lanes[0].cleanups.len(),
        1,
        "parent root must unwind via Step::Cleanup"
    );
    assert_eq!(fs::read(target2.join("sub/x.txt")).unwrap(), b"nested-body");
    assert_no_stage_artifacts(&target2);
}

/// Wave 1 C.3b (Snapshots — live lazy-parent credit before Finish, non-consuming and non-doubling):
/// For absent `RouteOnly` `p/` and reopened `p/a`, after `p` group materializes `p/` and writes
/// `p/a` (BEFORE `p` finishes), two consecutive `report_snapshot()` calls AND the terminal
/// post-finish report MUST all agree on `directories_created == 1`, `files_copied == 1`,
/// `visible_completed == 2`, `lazy_ancestors_materialized == 1`, and `materialized_lazy_ancestors == ["p"]`,
/// with sampling neither consuming nor doubling credit on `Finish`.
#[test]
fn w1c_snapshots_reflect_live_lazy_parent_credit_without_consuming_or_doubling() {
    use diff_dirs_tree_inspect::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    let s = Scratch::new("w1c-snapshot-lazy-parent");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("p/a"), b"lazy-leaf");
    fs::create_dir(&target).unwrap();

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("p", true, true)]),
    );
    manifest.insert(PathBuf::from("p"), DeclaredDirectory::PhysicalSubtree);
    let mut cfg = SyncStreamConfig::default();
    cfg.walker.input = DirectoryInput::manifest(manifest);

    let mut stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        cfg,
    )
    .unwrap();

    // Step 1: root group queues `p` as CreateIfNeeded (nothing created on disk yet).
    assert!(stream.step_once().unwrap());
    assert!(!target.join("p").exists());
    let before_mat = stream.report_snapshot();
    assert_eq!(
        before_mat.lanes[0].accounting.progress.directories_created,
        0
    );
    assert_eq!(before_mat.lanes[0].accounting.visible_completed, 0);
    assert_eq!(
        before_mat.lanes[0].accounting.lazy_ancestors_materialized,
        0
    );
    assert!(before_mat.lanes[0].materialized_lazy_ancestors.is_empty());

    // Step 2: `p` group materializes `p/` and writes `p/a`, while `p` has NOT yet finished!
    assert!(stream.step_once().unwrap());
    assert!(target.join("p").is_dir());
    assert_eq!(fs::read(target.join("p/a")).unwrap(), b"lazy-leaf");

    // Take TWO snapshots BEFORE `p`'s Step::Finish!
    let snap1 = stream.report_snapshot();
    let snap2 = stream.report_snapshot();

    // Now finish `p` and root and collect terminal report!
    while stream.step_once().unwrap() {}
    let terminal = stream.into_report();

    for (label, rep) in [
        ("snap1", &snap1),
        ("snap2", &snap2),
        ("terminal", &terminal),
    ] {
        let l = &rep.lanes[0];
        assert_eq!(l.accounting.progress.directories_created, 1, "{label}");
        assert_eq!(l.accounting.progress.files_copied, 1, "{label}");
        assert_eq!(
            l.accounting.visible_completed, 2,
            "{label}: p dir + p/a file"
        );
        assert_eq!(l.accounting.local_completed, 2, "{label}");
        assert_eq!(l.accounting.lazy_ancestors_materialized, 1, "{label}");
        assert_eq!(l.accounting.planned, 2, "{label}: p/a + materialized p");
        assert_eq!(
            l.materialized_lazy_ancestors,
            vec![PathBuf::from("p")],
            "{label}"
        );
    }
    assert_eq!(terminal.lanes[0].outcome, LaneOutcome::Completed);
    assert!(terminal.lanes[0].accounting.policy.satisfied);
}

/// Wave 1 C.4a (Resume — exhaustive legal cut replay under narrowed focus, PartsV7):
/// Fixture: both trees have `docs/a` and `zzz/z`; target also has `docs/local`.
/// Root is `PhysicalSubtree`; `docs` is narrowed to `Focused([endpoint("a", true, true)])`.
/// Replays EVERY legal quiescent cut (0..=total_steps, explicitly covering both right after
/// `docs` finishes AND while `zzz` is active!) through JSON `PartsV7` serialization and resume
/// with identical inputs for BOTH writer and read-only lanes.
/// Every cut MUST match the uninterrupted run: `last_coverage == Partial { pruned_children: 0 }`,
/// `observed.scoped == true`, `observed.is_clean() == false`, exact recipe comparator identity,
/// and `docs/local` intact. Also verifies a full physical control across every cut and
/// caller-abandoned pruning surviving pause.
#[cfg(feature = "experimental-continuation")]
#[test]
fn w1c_resume_every_legal_cut_preserves_partiality_summary_and_obligations_in_parts_v7() {
    use diff_dirs_tree_inspect::{DeclaredDirectory, FocusedEntry, StatChecks};
    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime};

    let s = Scratch::new("w1c-resume-every-cut");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    let recipe = ComparisonRecipe::stat(StatChecks::SIZE);

    let make_trees = |tag: &str| -> (PathBuf, PathBuf, PathBuf) {
        let donor = s.path(&format!("{tag}_donor"));
        let target_w = s.path(&format!("{tag}_writer"));
        let target_ro = s.path(&format!("{tag}_ro"));
        for root in [&donor, &target_w, &target_ro] {
            write_file(root.join("docs/a"), b"same-a");
            write_file(root.join("zzz/z"), b"same-z");
            for rel in ["docs/a", "zzz/z"] {
                fs::File::options()
                    .write(true)
                    .open(root.join(rel))
                    .unwrap()
                    .set_modified(mtime)
                    .unwrap();
            }
        }
        write_file(target_w.join("docs/local"), b"local-extra");
        write_file(target_ro.join("docs/local"), b"local-extra");
        (donor, target_w, target_ro)
    };

    let make_manifest = || {
        let mut manifest = BTreeMap::new();
        manifest.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
        manifest.insert(
            PathBuf::from("docs"),
            DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", true, true)]),
        );
        DirectoryInput::manifest(manifest)
    };

    // 1. Measure uninterrupted reference run and total step count.
    let (ref_donor, ref_w, ref_ro) = make_trees("ref");
    let mut ref_cfg = SyncStreamConfig::default().with_collect_observed_summary(true);
    ref_cfg.walker.input = make_manifest();
    let mut ref_q = QuiescentSync::bind(
        ObserveAll::including_one_sided().with_recipe(recipe),
        MirrorEffectPolicy::default(),
        &ref_donor,
        vec![
            StreamLaneSpec::writer(&ref_w, ScopeOptions::default()),
            StreamLaneSpec::read_only(&ref_ro),
        ],
        ref_cfg,
    )
    .unwrap();
    let mut total_steps = 0usize;
    while ref_q.step_once().unwrap() {
        total_steps += 1;
    }
    assert!(
        total_steps >= 5,
        "expected root, docs, docs-finish, zzz, zzz-finish, root-finish; got {total_steps}"
    );
    let ref_report = ref_q.into_report();

    // 2. Replay EVERY legal quiescent cut `cut in 0..=total_steps` (specifically covering
    //    right after `docs` finishes AND while `zzz` is active!).
    let mut saw_after_docs_finish = false;
    let mut saw_zzz_active = false;
    for cut in 0..=total_steps {
        let (donor, target_w, target_ro) = make_trees(&format!("cut_{cut}"));
        let mut cfg = SyncStreamConfig::default().with_collect_observed_summary(true);
        cfg.walker.input = make_manifest();
        let mut q = QuiescentSync::bind(
            ObserveAll::including_one_sided().with_recipe(recipe),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(&target_w, ScopeOptions::default()),
                StreamLaneSpec::read_only(&target_ro),
            ],
            cfg,
        )
        .unwrap();

        for _ in 0..cut {
            assert!(q.step_once().unwrap(), "cut {cut} should still have steps");
        }
        let PauseStatus::Paused(parts) = q.pause().unwrap() else {
            panic!("all paired cuts in narrowed fixture must be quiescent (cut={cut})");
        };
        assert_eq!(parts.version, PARTS_V7_VERSION);

        // Observe the exact two critical boundary cuts:
        if !parts.frames.is_empty()
            && parts.frames[0].relative.as_os_str().is_empty()
            && parts.frames[0].pending_children.len() == 1
            && parts.frames[0].pending_children[0].name == "zzz"
            && (parts.frames.len() == 1
                || (parts.frames.len() == 2
                    && parts.frames[1].relative == Path::new("docs")
                    && parts.frames[1].lanes.is_empty()))
        {
            saw_after_docs_finish = true;
            assert!(
                parts.frames[0].lanes.iter().all(|l| l.focused_scope),
                "cut {cut}: root frame MUST persist focused_scope=true after docs finishes"
            );
        }
        if parts.frames.len() == 2
            && parts.frames[1].relative == Path::new("zzz")
            && !parts.frames[1].lanes.is_empty()
        {
            saw_zzz_active = true;
            assert!(
                parts.frames[0].lanes.iter().all(|l| l.focused_scope),
                "cut {cut}: root frame MUST persist focused_scope=true while zzz is active"
            );
        }

        // JSON round-trip PartsV7 and resume with identical inputs.
        let json = serde_json::to_string(&parts).unwrap();
        let decoded: PartsV7<()> = serde_json::from_str(&json).unwrap();
        let resumed_report = QuiescentSync::resume(
            decoded,
            ObserveAll::including_one_sided().with_recipe(recipe),
            MirrorEffectPolicy::default(),
            WalkerConfig {
                input: make_manifest(),
                ..WalkerConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        for (lane_idx, label) in [(0, "writer"), (1, "read_only")] {
            let got = &resumed_report.lanes[lane_idx];
            let exp = &ref_report.lanes[lane_idx];
            assert_eq!(got.outcome, exp.outcome, "cut={cut} {label}");
            assert_eq!(
                got.last_coverage,
                Some(Coverage::Partial { pruned_children: 0 }),
                "cut={cut} {label}: pause MUST NEVER improve Partial coverage to Complete"
            );
            assert_eq!(
                got.accounting.policy.satisfied, exp.accounting.policy.satisfied,
                "cut={cut} {label}"
            );
            let got_obs = got
                .observed
                .as_ref()
                .expect("observed summary must survive pause");
            let exp_obs = exp.observed.as_ref().expect("ref observed");
            assert_eq!(
                got_obs, exp_obs,
                "cut={cut} {label}: observed summary must match uninterrupted run exactly"
            );
            assert!(got_obs.scoped, "cut={cut} {label}");
            assert!(
                !got_obs.is_clean(),
                "cut={cut} {label}: pause must never invent cleanliness"
            );
            assert_eq!(
                got_obs.comparator.as_ref(),
                Some(&recipe.identity()),
                "cut={cut} {label}"
            );
        }
        assert!(
            target_w.join("docs/local").exists(),
            "cut={cut}: docs/local must survive"
        );
        assert!(
            target_ro.join("docs/local").exists(),
            "cut={cut}: ro docs/local must survive"
        );
    }
    assert!(
        saw_after_docs_finish,
        "must exercise cut immediately after docs finishes"
    );
    assert!(
        saw_zzz_active,
        "must exercise cut while later sibling zzz is active"
    );

    // 3. Full physical control across pause/resume: finds `docs/local`, `Complete`, `changed_dirs` parity!
    let (ctrl_donor, ctrl_w, ctrl_ro) = make_trees("ctrl_phys");
    let mut ctrl_q = QuiescentSync::bind(
        ObserveAll::including_one_sided().with_recipe(recipe),
        MirrorEffectPolicy::default(),
        &ctrl_donor,
        vec![
            StreamLaneSpec::writer(&ctrl_w, ScopeOptions::default()),
            StreamLaneSpec::read_only(&ctrl_ro),
        ],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap();
    // Pause after 4 steps (after docs finishes and zzz is entered).
    for _ in 0..4 {
        assert!(ctrl_q.step_once().unwrap());
    }
    let PauseStatus::Paused(ctrl_parts) = ctrl_q.pause().unwrap() else {
        panic!("expected quiescent pause on physical control");
    };
    let ctrl_decoded: PartsV7<()> =
        serde_json::from_str(&serde_json::to_string(&ctrl_parts).unwrap()).unwrap();
    let ctrl_report = QuiescentSync::resume(
        ctrl_decoded,
        ObserveAll::including_one_sided().with_recipe(recipe),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    for (lane_idx, label) in [(0, "ctrl_writer"), (1, "ctrl_ro")] {
        let lane = &ctrl_report.lanes[lane_idx];
        assert_eq!(lane.last_coverage, Some(Coverage::Complete), "{label}");
        let obs = lane.observed.as_ref().expect("ctrl observed");
        assert!(!obs.scoped, "{label}");
        assert!(obs.is_complete(), "{label}");
        assert!(!obs.is_clean(), "{label}");
        assert_eq!(obs.different, 1, "{label}");
        assert_eq!(
            obs.topmost_divergent,
            vec![PathBuf::from("docs")],
            "{label}"
        );
        assert_eq!(
            obs.changed_dirs,
            vec![PathBuf::from("docs"), PathBuf::new()],
            "{label}"
        );
    }
    assert!(!ctrl_w.join("docs/local").exists());
    assert!(ctrl_ro.join("docs/local").exists());

    // 4. Caller-abandoned prune MUST survive pause/resume and still withhold `policy.satisfied`!
    let (ab_donor, ab_w, _) = make_trees("abandoned");
    let mut ab_q = QuiescentSync::bind(
        ObserveAll::including_one_sided().with_recipe(recipe),
        MirrorEffectPolicy::default(),
        &ab_donor,
        vec![StreamLaneSpec::writer(&ab_w, ScopeOptions::default())],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap();
    assert!(ab_q.step_once().unwrap()); // visit root, queues `docs` and `zzz`
    assert_eq!(ab_q.prune_pending_children(0), 2);
    let PauseStatus::Paused(ab_parts) = ab_q.pause().unwrap() else {
        panic!("expected quiescent pause after pruning");
    };
    let ab_decoded: PartsV7<()> =
        serde_json::from_str(&serde_json::to_string(&ab_parts).unwrap()).unwrap();
    let ab_report = QuiescentSync::resume(
        ab_decoded,
        ObserveAll::including_one_sided().with_recipe(recipe),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(ab_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(ab_report.lanes[0].accounting.caller_pruned_children, 2);
    assert_eq!(ab_report.lanes[0].accounting.policy.excluded, 0);
    assert!(
        !ab_report.lanes[0].accounting.policy.satisfied,
        "caller-abandoned prune must still withhold satisfaction after pause/resume"
    );
}

/// Wave 1 C.4b (Resume — changed-policy and changed-input detection):
/// Resuming a `PartsV7` checkpoint with a mutated `MirrorEffectPolicy` (e.g. flipping
/// `remove_target_only`, `sharing_policy`, or `xattr_policy`), a mutated `ObserveAll`
/// recipe, a mutated `DirectoryInput` (e.g. narrowed manifest -> `Physical`), or a
/// mismatched caller-supplied `policy_identity` MUST fail with
/// `CheckpointError::PolicyMismatch` BEFORE admitting routes or mutating the filesystem.
#[cfg(feature = "experimental-continuation")]
#[test]
fn w1c_resume_rejects_changed_effect_policy_observation_policy_input_and_caller_identity() {
    use diff_dirs_transfer_sync::{SharingPolicy, UnknownSharingAction, XattrSyncPolicy};
    use diff_dirs_tree_inspect::{DeclaredDirectory, FocusedEntry, StatChecks, XattrNamespace};
    use std::collections::BTreeMap;

    let s = Scratch::new("w1c-resume-policy-mismatch");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("docs/a"), b"donor-a");
    write_file(target.join("docs/local"), b"target-local");

    let mut manifest = BTreeMap::new();
    manifest.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
    manifest.insert(
        PathBuf::from("docs"),
        DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", true, true)]),
    );

    let mut cfg = SyncStreamConfig::default().with_policy_identity("job-v1/docs-only");
    cfg.walker.input = DirectoryInput::manifest(manifest.clone());

    let mut q = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        cfg,
    )
    .unwrap();
    assert!(q.step_once().unwrap()); // Visit root, queue `docs`
    let PauseStatus::Paused(parts) = q.pause().unwrap() else {
        panic!("root must be quiescent");
    };
    assert!(!target.join("docs/a").exists());

    // 1. Changed `MirrorEffectPolicy` (flipping `remove_target_only`, `sharing_policy`, `xattr_policy`):
    for (label, bad_effect) in [
        (
            "remove_target_only",
            MirrorEffectPolicy::default().with_remove_target_only(false),
        ),
        (
            "sharing_policy",
            MirrorEffectPolicy::default().with_sharing_policy(SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            }),
        ),
        (
            "xattr_policy",
            MirrorEffectPolicy::default()
                .with_xattr_policy(XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly)),
        ),
    ] {
        let err = QuiescentSync::resume_with_policy_identity(
            parts.clone(),
            ObserveAll::including_one_sided(),
            bad_effect,
            WalkerConfig {
                input: DirectoryInput::manifest(manifest.clone()),
                ..WalkerConfig::default()
            },
            Some("job-v1/docs-only".to_owned()),
        )
        .err()
        .expect("must reject changed effect policy");
        assert!(
            matches!(
                err,
                CheckpointError::PolicyMismatch {
                    field: "effect_policy",
                    ..
                }
            ),
            "{label}: expected PolicyMismatch(effect_policy), got {err:?}"
        );
    }

    // 2. Changed `DirectoryInput` (manifest -> Physical):
    let err_input = QuiescentSync::resume_with_policy_identity(
        parts.clone(),
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig {
            input: DirectoryInput::Physical,
            ..WalkerConfig::default()
        },
        Some("job-v1/docs-only".to_owned()),
    )
    .err()
    .expect("must reject changed DirectoryInput");
    assert!(
        matches!(
            err_input,
            CheckpointError::PolicyMismatch {
                field: "directory_input",
                ..
            }
        ),
        "expected PolicyMismatch(directory_input), got {err_input:?}"
    );

    // 3. Changed `ObservationPolicy` (`ObserveAll` recipe changed from stat_key to SIZE):
    let err_obs = QuiescentSync::resume_with_policy_identity(
        parts.clone(),
        ObserveAll::including_one_sided().with_recipe(ComparisonRecipe::stat(StatChecks::SIZE)),
        MirrorEffectPolicy::default(),
        WalkerConfig {
            input: DirectoryInput::manifest(manifest.clone()),
            ..WalkerConfig::default()
        },
        Some("job-v1/docs-only".to_owned()),
    )
    .err()
    .expect("must reject changed observation policy");
    assert!(
        matches!(
            err_obs,
            CheckpointError::PolicyMismatch {
                field: "observation_policy",
                ..
            }
        ),
        "expected PolicyMismatch(observation_policy), got {err_obs:?}"
    );

    // 4. Changed or omitted caller `policy_identity`:
    for bad_id in [None, Some("job-v2/other".to_owned())] {
        let err_id = QuiescentSync::resume_with_policy_identity(
            parts.clone(),
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            WalkerConfig {
                input: DirectoryInput::manifest(manifest.clone()),
                ..WalkerConfig::default()
            },
            bad_id.clone(),
        )
        .err()
        .expect("must reject mismatched caller policy_identity");
        assert!(
            matches!(
                err_id,
                CheckpointError::PolicyMismatch {
                    field: "policy_identity",
                    ..
                }
            ),
            "bad_id={bad_id:?}: expected PolicyMismatch(policy_identity), got {err_id:?}"
        );
    }

    // None of the rejected resumes touched disk:
    assert!(!target.join("docs/a").exists());
    assert_eq!(
        fs::read(target.join("docs/local")).unwrap(),
        b"target-local"
    );

    // 5. Positive control: matching policy, input, and caller identity resumes and completes cleanly!
    let resumed = QuiescentSync::resume_with_policy_identity(
        parts,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig {
            input: DirectoryInput::manifest(manifest),
            ..WalkerConfig::default()
        },
        Some("job-v1/docs-only".to_owned()),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(resumed.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target.join("docs/a")).unwrap(), b"donor-a");
    assert_eq!(
        fs::read(target.join("docs/local")).unwrap(),
        b"target-local"
    );
}

/// Wave 2 · D1: Opening the donor regular file ONCE *before* retiring the receiver on
/// handle-based `DirectReplace` (`ReplaceLeaf` and `RenewOwned`) preserves the existing
/// target inode and exact bytes when the donor is unreadable (`chmod 000`), across `Copy`,
/// `ReflinkOrCopy`, and `ReflinkRequired`, while keeping normal replacement, real Btrfs
/// reflink, fresh creation, and symlink replacement controls passing.
#[cfg(unix)]
#[test]
fn d1_direct_replace_opens_donor_before_retiring_receiver_and_preserves_controls() {
    use std::os::unix::fs::{MetadataExt, symlink};

    // Guard: root bypasses `chmod 000` DAC permission checks.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }

    struct AlwaysRenewDirect;
    impl EffectPolicy<()> for AlwaysRenewDirect {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for slot in 0..builder.len() {
                let summary = builder.entry_summary(slot);
                match (
                    summary.source_kind.observed().and_then(|a| a.present()),
                    summary.target_kind.present(),
                ) {
                    (Some(Kind::File), Some(Kind::File)) => {
                        builder.renew_owned(slot, ReplaceMode::DirectReplace, "d1_test_renew")?;
                    }
                    _ => builder.keep(slot)?,
                }
            }
            Ok(())
        }
    }

    // 1. Unreadable donor regular file (`chmod 000 S/a`) across Copy, ReflinkOrCopy, ReflinkRequired
    //    for both ReplaceLeaf(DirectReplace) (file->file and file->symlink) and RenewOwned(DirectReplace).
    for policy in [
        CopyPolicy::Copy,
        CopyPolicy::ReflinkOrCopy,
        CopyPolicy::ReflinkRequired,
    ] {
        // 1a. ReplaceLeaf(DirectReplace): changed file over existing regular file.
        let s = Scratch::new("d1-unreadable-replace-file");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("a"), b"new-longer-unreadable-donor-bytes");
        write_file(target.join("a"), b"original-target-bytes");
        let orig_ino = fs::symlink_metadata(target.join("a")).unwrap().ino();
        set_mode(donor.join("a"), 0o000);

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: policy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        set_mode(donor.join("a"), 0o644);
        assert!(
            matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }),
            "{policy:?}: expected Failed"
        );
        let err = report.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary_effect_error");
        assert_eq!(
            err.stage, "open_donor",
            "{policy:?}: expected open_donor stage"
        );
        assert_eq!(
            err.kind,
            EffectErrorKind::Io {
                kind: std::io::ErrorKind::PermissionDenied,
                raw_os_error: Some(libc::EACCES),
            },
            "{policy:?}: expected PermissionDenied"
        );
        assert_eq!(
            report.lanes[0].accounting.visible_completed, 0,
            "{policy:?}: 0 visible completions"
        );
        assert_eq!(report.lanes[0].accounting.progress.files_copied, 0);
        assert_eq!(report.lanes[0].accounting.progress.files_reflinked, 0);
        assert_eq!(
            report.lanes[0].accounting.staging_slots_created, 0,
            "{policy:?}: 0 staging slots"
        );
        assert_eq!(
            fs::symlink_metadata(target.join("a")).unwrap().ino(),
            orig_ino,
            "{policy:?}: original target inode MUST be preserved when donor open fails"
        );
        assert_eq!(
            fs::read(target.join("a")).unwrap(),
            b"original-target-bytes",
            "{policy:?}: original target bytes MUST be preserved when donor open fails"
        );

        // 1b. ReplaceLeaf(DirectReplace): unreadable donor regular file replacing an existing symlink.
        let s_sym = Scratch::new("d1-unreadable-replace-sym");
        let donor_sym = s_sym.path("donor");
        let target_sym = s_sym.path("target");
        fs::create_dir_all(&donor_sym).unwrap();
        fs::create_dir_all(&target_sym).unwrap();
        write_file(donor_sym.join("a"), b"unreadable-donor");
        symlink("old-link-referent", target_sym.join("a")).unwrap();
        let orig_sym_ino = fs::symlink_metadata(target_sym.join("a")).unwrap().ino();
        set_mode(donor_sym.join("a"), 0o000);

        let report_sym = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
            &donor_sym,
            vec![StreamLaneSpec::writer(
                &target_sym,
                ScopeOptions {
                    copy_policy: policy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        set_mode(donor_sym.join("a"), 0o644);
        assert!(matches!(
            report_sym.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        assert_eq!(
            report_sym.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| e.stage),
            Some("open_donor"),
            "{policy:?}: file->symlink replacement must fail at open_donor before unlink"
        );
        assert_eq!(report_sym.lanes[0].accounting.visible_completed, 0);
        assert_eq!(
            fs::symlink_metadata(target_sym.join("a")).unwrap().ino(),
            orig_sym_ino
        );
        assert_eq!(
            fs::read_link(target_sym.join("a")).unwrap(),
            Path::new("old-link-referent")
        );

        // 1c. RenewOwned(DirectReplace): equal-file renewal with unreadable donor preserves old target.
        let s_ren = Scratch::new("d1-unreadable-renew");
        let donor_ren = s_ren.path("donor");
        let target_ren = s_ren.path("target");
        write_file(donor_ren.join("a"), b"same-bytes");
        write_file(target_ren.join("a"), b"same-bytes");
        let eq_mtime =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_760_000_000);
        fs::File::options()
            .write(true)
            .open(donor_ren.join("a"))
            .unwrap()
            .set_modified(eq_mtime)
            .unwrap();
        fs::File::options()
            .write(true)
            .open(target_ren.join("a"))
            .unwrap()
            .set_modified(eq_mtime)
            .unwrap();
        let orig_ren_ino = fs::symlink_metadata(target_ren.join("a")).unwrap().ino();
        set_mode(donor_ren.join("a"), 0o000);

        let report_ren = SyncStream::bind(
            ObserveAll::paired_only(),
            AlwaysRenewDirect,
            &donor_ren,
            vec![StreamLaneSpec::writer(
                &target_ren,
                ScopeOptions {
                    copy_policy: policy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        set_mode(donor_ren.join("a"), 0o644);
        assert!(matches!(
            report_ren.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        assert_eq!(
            report_ren.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| e.stage),
            Some("open_donor"),
            "{policy:?}: RenewOwned must fail at open_donor before unlink"
        );
        assert_eq!(report_ren.lanes[0].accounting.visible_completed, 0);
        assert_eq!(report_ren.lanes[0].accounting.renewed_owned, 0);
        assert_eq!(
            fs::symlink_metadata(target_ren.join("a")).unwrap().ino(),
            orig_ren_ino
        );
        assert_eq!(fs::read(target_ren.join("a")).unwrap(), b"same-bytes");
    }

    // 2. Positive controls: readable DirectReplace, RenewOwned, fresh CreateLeaf, and symlink replacement
    //    all succeed across Copy, ReflinkOrCopy, and ReflinkRequired (verifying real Btrfs reflink on Linux).
    for policy in [
        CopyPolicy::Copy,
        CopyPolicy::ReflinkOrCopy,
        CopyPolicy::ReflinkRequired,
    ] {
        let s = Scratch::new("d1-positive-controls");
        let donor = s.path("donor");
        let target = s.path("target");
        let payload = vec![b'D'; 32 * 1024];
        write_file(donor.join("replace.bin"), &payload);
        write_file(donor.join("fresh.bin"), &payload);
        symlink("new-target", donor.join("sym_over_file")).unwrap();
        symlink("new-link", donor.join("sym_over_sym")).unwrap();

        write_file(target.join("replace.bin"), b"old");
        write_file(target.join("sym_over_file"), b"was-file");
        symlink("old-link", target.join("sym_over_sym")).unwrap();
        let old_ino = fs::symlink_metadata(target.join("replace.bin"))
            .unwrap()
            .ino();

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: policy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(
            report.lanes[0].outcome,
            LaneOutcome::Completed,
            "{policy:?}: mirror should succeed"
        );
        assert_eq!(
            report.lanes[0].accounting.staging_slots_created, 0,
            "{policy:?}: 0 staging slots"
        );
        assert_eq!(report.lanes[0].accounting.visible_completed, 4);
        assert_eq!(fs::read(target.join("replace.bin")).unwrap(), payload);
        assert_ne!(
            fs::symlink_metadata(target.join("replace.bin"))
                .unwrap()
                .ino(),
            old_ino
        );
        assert_eq!(fs::read(target.join("fresh.bin")).unwrap(), payload);
        assert_eq!(
            fs::read_link(target.join("sym_over_file")).unwrap(),
            Path::new("new-target")
        );
        assert_eq!(
            fs::read_link(target.join("sym_over_sym")).unwrap(),
            Path::new("new-link")
        );
        if policy == CopyPolicy::Copy {
            assert_eq!(report.lanes[0].accounting.progress.files_copied, 2);
            assert_eq!(report.lanes[0].accounting.progress.files_reflinked, 0);
        } else if policy == CopyPolicy::ReflinkRequired {
            assert_eq!(report.lanes[0].accounting.progress.files_reflinked, 2);
            assert_eq!(report.lanes[0].accounting.progress.files_copied, 0);
        }
        assert_eq!(report.lanes[0].accounting.progress.symlinks_created, 2);
        assert_no_stage_artifacts(&target);

        // Positive control for RenewOwned(DirectReplace).
        let s_ren = Scratch::new("d1-positive-renew");
        let donor_ren = s_ren.path("donor");
        let target_ren = s_ren.path("target");
        write_file(donor_ren.join("a"), &payload);
        write_file(target_ren.join("a"), &payload);
        let eq_mtime =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_760_000_000);
        fs::File::options()
            .write(true)
            .open(donor_ren.join("a"))
            .unwrap()
            .set_modified(eq_mtime)
            .unwrap();
        fs::File::options()
            .write(true)
            .open(target_ren.join("a"))
            .unwrap()
            .set_modified(eq_mtime)
            .unwrap();
        let before_ino = fs::symlink_metadata(target_ren.join("a")).unwrap().ino();

        let ren_report = SyncStream::bind(
            ObserveAll::paired_only(),
            AlwaysRenewDirect,
            &donor_ren,
            vec![StreamLaneSpec::writer(
                &target_ren,
                ScopeOptions {
                    copy_policy: policy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(ren_report.lanes[0].outcome, LaneOutcome::Completed);
        assert_eq!(ren_report.lanes[0].accounting.renewed_owned, 1);
        assert_eq!(ren_report.lanes[0].accounting.visible_completed, 1);
        assert_eq!(ren_report.lanes[0].accounting.staging_slots_created, 0);
        assert_ne!(
            fs::symlink_metadata(target_ren.join("a")).unwrap().ino(),
            before_ino
        );
        assert_eq!(fs::read(target_ren.join("a")).unwrap(), payload);
        if policy == CopyPolicy::ReflinkRequired {
            assert_eq!(ren_report.lanes[0].accounting.progress.files_reflinked, 1);
        }
    }
}

/// Wave 2 · D2 (part 1): Structured failure side (`Donor` vs `Target`), failure disposition
/// (`PreRetirement`, `RetiredUnfilled`, `PublishedCleanupFailed`), and secondary cleanup error
/// preservation across unreadable donor, real incompatible Btrfs `+C` clone, simulated late
/// clone failure, and post-publication wrapper cleanup failure.
#[cfg(unix)]
#[test]
fn d2_failure_side_disposition_btrfs_nocow_clone_and_post_publication_cleanup() {
    use std::os::unix::fs::MetadataExt;
    use std::process::Command;

    // 1. Unreadable donor (`chmod 000 S/a`): identifies FailureSide::Donor and PreRetirement.
    if unsafe { libc::geteuid() } != 0 {
        let s = Scratch::new("d2-unreadable-donor");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("a"), b"donor-new-bytes");
        write_file(target.join("a"), b"target-old-bytes");
        let orig_ino = fs::symlink_metadata(target.join("a")).unwrap().ino();
        set_mode(donor.join("a"), 0o000);

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        set_mode(donor.join("a"), 0o644);
        let err = report.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary_effect_error");
        assert_eq!(err.stage, "open_donor");
        assert_eq!(err.side, FailureSide::Donor);
        assert_eq!(err.disposition, FailureDisposition::PreRetirement);
        assert_eq!(err.relative, Path::new("a"));
        assert_eq!(report.lanes[0].accounting.visible_completed, 0);
        assert_eq!(
            fs::symlink_metadata(target.join("a")).unwrap().ino(),
            orig_ino
        );
        assert_eq!(fs::read(target.join("a")).unwrap(), b"target-old-bytes");
    }

    // 2. Deterministic simulated late clone fault (always runs on all Unix hosts):
    //    - DirectReplace retires old target then fails -> RetiredUnfilled, target missing, 0 installs
    //    - AtomicStagedReplace fails in sibling stage -> PreRetirement, old inode & bytes intact, 0 residue
    for mode in [ReplaceMode::DirectReplace, ReplaceMode::AtomicStagedReplace] {
        let s = Scratch::new("d2-simulated-late-clone");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("a"), b"replacement-payload-bytes");
        write_file(target.join("a"), b"old-payload");
        let orig_ino = fs::symlink_metadata(target.join("a")).unwrap().ino();

        let faults = StreamFaults::new();
        faults.inject_clone_error("a", "simulated post-open clone failure");

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default().with_replace_mode(mode),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkRequired,
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert!(matches!(
            report.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        let err = report.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("primary_effect_error");
        assert_eq!(err.kind, EffectErrorKind::InjectedFault);
        assert_eq!(err.side, FailureSide::Target);
        assert_eq!(report.lanes[0].accounting.visible_completed, 0);
        assert_eq!(report.lanes[0].accounting.progress.files_copied, 0);
        assert_eq!(report.lanes[0].accounting.progress.files_reflinked, 0);
        assert_no_stage_artifacts(&target);

        if mode == ReplaceMode::DirectReplace {
            assert_eq!(err.disposition, FailureDisposition::RetiredUnfilled);
            assert!(
                !target.join("a").exists(),
                "DirectReplace retired old target before late fault"
            );
            assert!(
                err.to_string()
                    .contains("old target retired, installation incomplete")
            );
        } else {
            assert_eq!(err.disposition, FailureDisposition::PreRetirement);
            assert_eq!(
                fs::symlink_metadata(target.join("a")).unwrap().ino(),
                orig_ino
            );
            assert_eq!(fs::read(target.join("a")).unwrap(), b"old-payload");
        }
    }

    // 3. Real incompatible Btrfs clone (`chattr +C` no-CoW target directory on Btrfs).
    //    First establish incompatibility on a disposable sibling probe; skip cleanly if host
    //    filesystem or `chattr` does not support `+C` no-CoW incompatibility.
    #[cfg(target_os = "linux")]
    {
        let s = Scratch::new("d2-btrfs-nocow-clone");
        let probe_donor = s.path("probe_donor");
        let probe_nocow = s.path("probe_nocow");
        fs::create_dir(&probe_donor).unwrap();
        fs::create_dir(&probe_nocow).unwrap();

        let chattr_ok = Command::new("chattr")
            .arg("+C")
            .arg(&probe_nocow)
            .status()
            .is_ok_and(|st| st.success());

        let donor_bytes = vec![0x5Au8; 32 * 1024];
        write_file(probe_donor.join("probe.bin"), &donor_bytes);
        let probe_incompat = chattr_ok && {
            let src_f = fs::File::open(probe_donor.join("probe.bin")).unwrap();
            let dst_f = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(probe_nocow.join("probe.bin"))
                .unwrap();
            let clone_res = rustix::fs::ioctl_ficlone(&dst_f, &src_f);
            clone_res.is_err()
        };

        if probe_incompat {
            // 3a. AtomicStagedReplace + ReflinkRequired on +C target: preserves old inode & bytes, 0 residue.
            let donor = s.path("donor");
            let target_staged = s.path("target_staged");
            let target_direct = s.path("target_direct");
            let target_fallback = s.path("target_fallback");
            write_file(donor.join("a"), &donor_bytes);
            for t in [&target_staged, &target_direct, &target_fallback] {
                fs::create_dir(t).unwrap();
                assert!(
                    Command::new("chattr")
                        .arg("+C")
                        .arg(t)
                        .status()
                        .unwrap()
                        .success()
                );
                write_file(t.join("a"), b"existing-good-target-bytes");
            }
            let staged_ino = fs::symlink_metadata(target_staged.join("a")).unwrap().ino();

            let staged_rep = SyncStream::bind(
                ObserveAll::paired_only(),
                MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::AtomicStagedReplace),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target_staged,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert!(matches!(
                staged_rep.lanes[0].outcome,
                LaneOutcome::Failed { .. }
            ));
            let staged_err = staged_rep.lanes[0]
                .primary_effect_error
                .as_ref()
                .expect("primary_effect_error");
            assert_eq!(staged_err.stage, "reflink_file");
            assert_eq!(staged_err.side, FailureSide::Target);
            assert_eq!(staged_err.disposition, FailureDisposition::PreRetirement);
            assert_eq!(staged_rep.lanes[0].accounting.visible_completed, 0);
            assert_eq!(staged_rep.lanes[0].accounting.progress.files_reflinked, 0);
            assert_eq!(staged_rep.lanes[0].accounting.progress.files_copied, 0);
            assert_eq!(
                fs::symlink_metadata(target_staged.join("a")).unwrap().ino(),
                staged_ino,
                "AtomicStagedReplace must preserve original inode on real Btrfs +C clone failure"
            );
            assert_eq!(
                fs::read(target_staged.join("a")).unwrap(),
                b"existing-good-target-bytes"
            );
            assert_no_stage_artifacts(&target_staged);

            // 3b. DirectReplace + ReflinkRequired on +C target: old name retired, reports RetiredUnfilled.
            let direct_rep = SyncStream::bind(
                ObserveAll::paired_only(),
                MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target_direct,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert!(matches!(
                direct_rep.lanes[0].outcome,
                LaneOutcome::Failed { .. }
            ));
            let direct_err = direct_rep.lanes[0]
                .primary_effect_error
                .as_ref()
                .expect("primary_effect_error");
            assert_eq!(direct_err.stage, "reflink_file");
            assert_eq!(direct_err.side, FailureSide::Target);
            assert_eq!(direct_err.disposition, FailureDisposition::RetiredUnfilled);
            assert_eq!(direct_rep.lanes[0].accounting.visible_completed, 0);
            assert_eq!(direct_rep.lanes[0].accounting.progress.files_reflinked, 0);
            assert_eq!(direct_rep.lanes[0].accounting.progress.files_copied, 0);
            assert!(
                !target_direct.join("a").exists(),
                "DirectReplace retired target before real FICLONE EINVAL"
            );
            assert_no_stage_artifacts(&target_direct);

            // 3c. Positive control: DirectReplace + ReflinkOrCopy on +C target falls back to copy on the same open handle!
            let fb_rep = SyncStream::bind(
                ObserveAll::paired_only(),
                MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target_fallback,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkOrCopy,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert_eq!(fb_rep.lanes[0].outcome, LaneOutcome::Completed);
            assert_eq!(fb_rep.lanes[0].accounting.progress.files_copied, 1);
            assert_eq!(fb_rep.lanes[0].accounting.progress.files_reflinked, 0);
            assert_eq!(fs::read(target_fallback.join("a")).unwrap(), donor_bytes);
        } else {
            eprintln!(
                "SKIPPED: host filesystem/chattr does not exhibit Btrfs +C no-CoW FICLONE incompatibility"
            );
        }
    }

    // 4. Late cleanup failure after publication (`PrivateStage` Tier 2 wrapper removal fails +
    //    secondary unwind cleanup error): preserves PublishedCleanupFailed, published_roots,
    //    visible_completed, AND secondary cleanup error.
    let s = Scratch::new("d2-post-publish-cleanup");
    let donor = s.path("donor");
    let target = s.path("target"); // absent target root -> Tier 2 PrivateStage under 0755 scratch root
    write_file(donor.join("hello.txt"), b"published-bytes");
    set_mode(&s.root, 0o755);

    let faults = StreamFaults::new();
    faults.inject_wrapper_cleanup_error("", "simulated wrapper rmdir failure");
    faults.inject_cleanup_error("", "simulated secondary unwind cleanup error");

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target,
            ScopeOptions {
                publication: PublicationPolicy::RequirePrivate,
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let err = report.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("primary_effect_error");
    assert_eq!(err.stage, "remove_private_wrapper");
    assert_eq!(err.side, FailureSide::Target);
    assert_eq!(err.disposition, FailureDisposition::PublishedCleanupFailed);
    assert_eq!(report.lanes[0].accounting.published_roots, 1);
    assert_eq!(report.lanes[0].accounting.visible_completed, 2);
    assert_eq!(report.lanes[0].accounting.progress.files_copied, 1);
    assert_eq!(report.lanes[0].accounting.progress.directories_created, 1);
    assert_eq!(
        fs::read(target.join("hello.txt")).unwrap(),
        b"published-bytes"
    );
    match &report.lanes[0].outcome {
        LaneOutcome::Failed {
            secondary_cleanup,
            visible_completed,
            ..
        } => {
            assert_eq!(*visible_completed, 2);
            assert_eq!(
                secondary_cleanup.len(),
                1,
                "secondary cleanup error must not be dropped"
            );
            assert_eq!(secondary_cleanup[0].stage, "cleanup");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

/// Wave 2 · D2 (part 2): Incremental collapse interior removal accounting and postorder
/// surviving-directory mode restoration under read-only (`0550`) parents, including secondary
/// cleanup error reporting when restoration fails.
#[cfg(unix)]
#[test]
fn d2_collapse_incremental_interior_removal_credits_first_deletion_and_restores_readonly_parents() {
    // 1. Single-level read-only (`0550`) collapsed directory:
    //    `first.txt` deletes successfully, `second.txt` fails -> first deletion credited,
    //    `second.txt` intact, surviving `T/a` restored to `0550`, zero secondary errors.
    {
        let s = Scratch::new("d2-collapse-second-unlink-fail");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("a"), b"incoming-leaf");
        write_file(target.join("a/first.txt"), b"remove-me-first");
        write_file(target.join("a/second.txt"), b"must-survive");
        set_mode(target.join("a"), 0o550);

        let faults = StreamFaults::new();
        faults.inject_write_error("a/second.txt", "injected second interior unlink failure");

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        let err = lane
            .primary_effect_error
            .as_ref()
            .expect("primary_effect_error");
        assert_eq!(err.relative, Path::new("a/second.txt"));
        assert_eq!(err.kind, EffectErrorKind::InjectedFault);
        assert!(err.secondary.is_empty());

        // First deletion MUST be credited!
        assert_eq!(
            lane.accounting.progress.files_removed, 1,
            "first interior unlink must be credited"
        );
        assert_eq!(lane.accounting.progress.directories_removed, 0);
        assert_eq!(lane.accounting.progress.files_copied, 0);
        assert_eq!(lane.accounting.visible_completed, 1);
        assert_eq!(
            lane.accounting.progress.directory_permissions_set, 2,
            "1 relax + 1 restore chmod on surviving T/a"
        );
        match &lane.outcome {
            LaneOutcome::Failed {
                visible_completed,
                secondary_cleanup,
                ..
            } => {
                assert_eq!(*visible_completed, 1);
                assert!(secondary_cleanup.is_empty());
            }
            other => panic!("expected Failed, got {other:?}"),
        }

        // Disk state: first.txt gone, second.txt intact, T/a restored to 0550, 0 stage residue!
        assert_eq!(
            get_mode(target.join("a")),
            0o550,
            "surviving T/a must be restored to 0550"
        );
        assert_eq!(lane.accounting.progress.files_reflinked, 0);
        assert_eq!(lane.accounting.progress.symlinks_created, 0);
        assert_no_stage_artifacts(&target);
        // Relax temporarily to read/assert children and allow TempDir cleanup.
        set_mode(target.join("a"), 0o750);
        assert!(
            !target.join("a/first.txt").exists(),
            "first.txt was actually deleted"
        );
        assert_eq!(
            fs::read(target.join("a/second.txt")).unwrap(),
            b"must-survive"
        );
    }

    // 2. Nested `0550` parent chain (`T/a` = 0550, `T/a/sub` = 0550) with an injected
    //    restoration failure on `a/sub`:
    //    - `T/a/root_removed.txt` and `T/a/sub/first.txt` both credited (`files_removed == 2`)
    //    - `T/a/sub/second.txt` survives intact
    //    - both `T/a/sub` and `T/a` restored to `0550` in strict postorder
    //    - injected restoration failure is captured as secondary cleanup error on BOTH
    //      `primary_effect_error.secondary` and `LaneOutcome::Failed { secondary_cleanup, .. }`!
    {
        let s = Scratch::new("d2-collapse-nested-0550-secondary");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("a"), b"incoming-leaf");
        write_file(target.join("a/root_removed.txt"), b"root-leaf");
        write_file(target.join("a/sub/first.txt"), b"sub-first");
        write_file(target.join("a/sub/second.txt"), b"sub-second-survives");
        set_mode(target.join("a/sub"), 0o550);
        set_mode(target.join("a"), 0o550);

        let faults = StreamFaults::new();
        faults.inject_write_error("a/sub/second.txt", "injected nested second unlink failure");
        faults.inject_cleanup_error("a/sub", "injected surviving dir mode restore failure");

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        let err = lane
            .primary_effect_error
            .as_ref()
            .expect("primary_effect_error");
        assert_eq!(err.relative, Path::new("a/sub/second.txt"));
        assert_eq!(
            err.secondary.len(),
            1,
            "secondary restoration error must be attached to EffectError"
        );
        assert_eq!(err.secondary[0].relative, Path::new("a/sub"));
        assert_eq!(err.secondary[0].stage, "cleanup");

        assert_eq!(lane.accounting.progress.files_removed, 2);
        assert_eq!(lane.accounting.progress.directories_removed, 0);
        assert_eq!(lane.accounting.progress.files_copied, 0);
        assert_eq!(lane.accounting.progress.files_reflinked, 0);
        assert_eq!(lane.accounting.progress.symlinks_created, 0);
        assert_eq!(lane.accounting.visible_completed, 2);
        assert_eq!(lane.accounting.progress.directory_permissions_set, 4);
        match &lane.outcome {
            LaneOutcome::Failed {
                visible_completed,
                secondary_cleanup,
                ..
            } => {
                assert_eq!(*visible_completed, 2);
                assert_eq!(
                    secondary_cleanup.len(),
                    1,
                    "secondary cleanup error must reach LaneOutcome::Failed"
                );
                assert_eq!(secondary_cleanup[0].relative, Path::new("a/sub"));
                assert_eq!(secondary_cleanup[0].stage, "cleanup");
            }
            other => panic!("expected Failed, got {other:?}"),
        }

        assert_eq!(
            get_mode(target.join("a")),
            0o550,
            "outer surviving T/a must be restored to 0550"
        );
        assert_eq!(
            get_mode(target.join("a/sub")),
            0o550,
            "inner surviving T/a/sub must be restored to 0550"
        );
        assert_no_stage_artifacts(&target);
        set_mode(target.join("a"), 0o750);
        set_mode(target.join("a/sub"), 0o750);
        assert!(!target.join("a/root_removed.txt").exists());
        assert!(!target.join("a/sub/first.txt").exists());
        assert_eq!(
            fs::read(target.join("a/sub/second.txt")).unwrap(),
            b"sub-second-survives"
        );
    }

    // 3. Collapse complete removal followed by late publish failure (under D3, donor-open
    //    failures fail PreRetirement before removal; a post-removal rename/publish failure
    //    is the remaining RetiredUnfilled case): all interior + directory removals are credited,
    //    the unpublished sibling stage is cleaned up (0 residue), and 0 installs are credited.
    {
        let s = Scratch::new("d2-collapse-post-remove-publish-fail");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("a"), b"staged-incoming-leaf");
        write_file(target.join("a/old.txt"), b"old-child");

        let faults = StreamFaults::new();
        faults.inject_publish_error("a", "injected post-removal publish failure");

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        let err = lane
            .primary_effect_error
            .as_ref()
            .expect("primary_effect_error");
        assert_eq!(err.stage, "publish");
        assert_eq!(err.side, FailureSide::Target);
        assert_eq!(err.disposition, FailureDisposition::RetiredUnfilled);
        assert!(err.secondary.is_empty());
        assert_eq!(lane.accounting.progress.files_removed, 1);
        assert_eq!(lane.accounting.progress.directories_removed, 1);
        assert_eq!(lane.accounting.progress.files_copied, 0);
        assert_eq!(lane.accounting.progress.files_reflinked, 0);
        assert_eq!(lane.accounting.progress.symlinks_created, 0);
        assert_eq!(lane.accounting.visible_completed, 2);
        assert!(!target.join("a").exists());
        assert_no_stage_artifacts(&target);
    }
}

/// Wave 2 · D3: Protect directory-to-file (`Collapse`) separately by staging the incoming leaf
/// in an exclusive sibling slot outside the doomed subtree AFTER authority & read-only preflight
/// and BEFORE deleting any descendant. Covers:
/// - Unreadable donor (`chmod 000 S/a`) over `T/a/old.txt` via both `SyncStream` and `facade::mirror`,
///   and under a read-only (`0550`) parent directory (restored on `Step::Cleanup`)
/// - Real incompatible Btrfs `chattr +C` clone (`ReflinkRequired` preserves `T/a` untouched;
///   `ReflinkOrCopy` positive control falls back and completes)
/// - Simulated late stage-prep failure (`inject_clone_error`) preserving `T/a` untouched
/// - Post-removal publish/rename failure (`inject_publish_error`) for both file and symlink
/// - Positive controls: read-only `0444` file with mtime + `user.*` xattrs, symlink collapse,
///   and pre-existing lookalike/colliding `.diff-dirs-leaf-<pid>-*` sibling files.
#[cfg(unix)]
#[test]
fn d3_collapse_stages_leaf_before_removal_preserves_subtree_and_cleans_up() {
    use std::os::unix::fs::{MetadataExt, symlink};
    use std::time::{Duration, SystemTime};

    // 1. Unreadable donor (`chmod 000 S/a`) over `T/a/old.txt`:
    //    `PreRetirement`, `FailureSide::Donor`, `T/a` & descendants untouched, 0 removals, 0 installs, 0 residue.
    if unsafe { libc::geteuid() } != 0 {
        for policy in [
            CopyPolicy::Copy,
            CopyPolicy::ReflinkOrCopy,
            CopyPolicy::ReflinkRequired,
        ] {
            let s = Scratch::new("d3-collapse-unreadable-donor");
            let donor = s.path("donor");
            let target = s.path("target");
            write_file(donor.join("a"), b"unreadable-donor-collapse-payload");
            write_file(target.join("a/old.txt"), b"keep-me-intact");
            write_file(target.join("a/sub/nested.txt"), b"nested-intact");
            let orig_dir_ino = fs::symlink_metadata(target.join("a")).unwrap().ino();
            let orig_child_ino = fs::symlink_metadata(target.join("a/old.txt"))
                .unwrap()
                .ino();
            set_mode(donor.join("a"), 0o000);

            let report = SyncStream::bind(
                ObserveAll::paired_only(),
                MirrorEffectPolicy::default(),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target,
                    ScopeOptions {
                        copy_policy: policy,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            set_mode(donor.join("a"), 0o644);
            let lane = &report.lanes[0];
            assert!(
                matches!(lane.outcome, LaneOutcome::Failed { .. }),
                "{policy:?}: expected Failed"
            );
            let err = lane
                .primary_effect_error
                .as_ref()
                .expect("primary_effect_error");
            assert_eq!(
                err.stage, "open_donor",
                "{policy:?}: expected open_donor stage"
            );
            assert_eq!(
                err.side,
                FailureSide::Donor,
                "{policy:?}: expected Donor side"
            );
            assert_eq!(
                err.disposition,
                FailureDisposition::PreRetirement,
                "{policy:?}: unreadable donor collapse MUST fail PreRetirement"
            );
            assert!(err.secondary.is_empty());
            assert_eq!(lane.accounting.progress.files_removed, 0);
            assert_eq!(lane.accounting.progress.directories_removed, 0);
            assert_eq!(lane.accounting.progress.files_copied, 0);
            assert_eq!(lane.accounting.progress.files_reflinked, 0);
            assert_eq!(lane.accounting.progress.symlinks_created, 0);
            assert_eq!(lane.accounting.visible_completed, 0);
            assert_eq!(lane.accounting.staging_slots_created, 0);
            assert!(
                target.join("a").is_dir(),
                "{policy:?}: T/a dir must survive"
            );
            assert_eq!(
                fs::symlink_metadata(target.join("a")).unwrap().ino(),
                orig_dir_ino
            );
            assert_eq!(
                fs::symlink_metadata(target.join("a/old.txt"))
                    .unwrap()
                    .ino(),
                orig_child_ino
            );
            assert_eq!(
                fs::read(target.join("a/old.txt")).unwrap(),
                b"keep-me-intact"
            );
            assert_eq!(
                fs::read(target.join("a/sub/nested.txt")).unwrap(),
                b"nested-intact"
            );
            assert_no_stage_artifacts(&target);
        }

        // 1b. Same unreadable donor over `T/a/old.txt` via `facade::mirror`.
        {
            let s = Scratch::new("d3-collapse-unreadable-facade-mirror");
            let donor = s.path("donor");
            let target = s.path("target");
            write_file(donor.join("a"), b"unreadable-donor");
            write_file(target.join("a/old.txt"), b"facade-old-child");
            let orig_child_ino = fs::symlink_metadata(target.join("a/old.txt"))
                .unwrap()
                .ino();
            set_mode(donor.join("a"), 0o000);

            let failure = diff_dirs_transfer_sync::mirror(&donor, &target, CopyPolicy::Copy)
                .expect_err("facade::mirror must fail on unreadable collapse donor");
            set_mode(donor.join("a"), 0o644);

            assert_eq!(failure.primary.operation, "open_donor");
            assert_eq!(failure.primary.path, donor.join("a"));
            assert_eq!(failure.completed.files_removed, 0);
            assert_eq!(failure.completed.directories_removed, 0);
            assert_eq!(failure.completed.files_copied, 0);
            assert_eq!(failure.completed.files_reflinked, 0);
            assert_eq!(failure.completed.symlinks_created, 0);
            assert!(failure.secondary.is_empty());
            assert!(target.join("a").is_dir());
            assert_eq!(
                fs::symlink_metadata(target.join("a/old.txt"))
                    .unwrap()
                    .ino(),
                orig_child_ino
            );
            assert_eq!(
                fs::read(target.join("a/old.txt")).unwrap(),
                b"facade-old-child"
            );
            assert_no_stage_artifacts(&target);
        }

        // 1c. Read-only (`0550`) parent directory around doomed `T/ro/a`:
        //     `ensure_writable` relaxes `T/ro`, then donor open fails -> `Step::Cleanup` MUST
        //     restore `T/ro` back to `0550` while leaving `T/ro/a/old.txt` intact!
        {
            let s = Scratch::new("d3-collapse-ro-parent-restore-on-stage-fail");
            let donor = s.path("donor");
            let target = s.path("target");
            write_file(donor.join("ro/a"), b"unreadable-under-ro-parent");
            write_file(target.join("ro/a/old.txt"), b"must-survive-under-ro-parent");
            set_mode(target.join("ro"), 0o550);
            set_mode(donor.join("ro/a"), 0o000);

            let report = SyncStream::bind(
                ObserveAll::paired_only(),
                MirrorEffectPolicy::default(),
                &donor,
                vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            set_mode(donor.join("ro/a"), 0o644);
            let lane = &report.lanes[0];
            let err = lane
                .primary_effect_error
                .as_ref()
                .expect("primary_effect_error");
            assert_eq!(err.stage, "open_donor");
            assert_eq!(err.side, FailureSide::Donor);
            assert_eq!(err.disposition, FailureDisposition::PreRetirement);
            assert_eq!(lane.accounting.progress.files_removed, 0);
            assert_eq!(lane.accounting.progress.directories_removed, 0);
            assert_eq!(lane.accounting.visible_completed, 0);
            assert_eq!(
                get_mode(target.join("ro")),
                0o550,
                "relaxed 0550 parent MUST be restored on Step::Cleanup"
            );
            assert_no_stage_artifacts(&target.join("ro"));
            set_mode(target.join("ro"), 0o750);
            assert_eq!(
                fs::read(target.join("ro/a/old.txt")).unwrap(),
                b"must-survive-under-ro-parent"
            );
        }
    }

    // 2. Real incompatible Btrfs `chattr +C` clone (`ReflinkRequired`) over `T/a/old.txt`:
    //    `PreRetirement`, `T/a` & `T/a/old.txt` untouched, 0 removals, 0 installs, 0 residue.
    //    Plus positive control: `ReflinkOrCopy` on `+C` falls back to copy and completes collapse.
    #[cfg(target_os = "linux")]
    {
        use std::process::Command;

        let s = Scratch::new("d3-collapse-btrfs-nocow");
        let probe_donor = s.path("probe_donor");
        let probe_nocow = s.path("probe_nocow");
        fs::create_dir(&probe_donor).unwrap();
        fs::create_dir(&probe_nocow).unwrap();

        let chattr_ok = Command::new("chattr")
            .arg("+C")
            .arg(&probe_nocow)
            .status()
            .is_ok_and(|st| st.success());

        let donor_bytes = vec![0x3Cu8; 32 * 1024];
        write_file(probe_donor.join("probe.bin"), &donor_bytes);
        let probe_incompat = chattr_ok && {
            let src_f = fs::File::open(probe_donor.join("probe.bin")).unwrap();
            let dst_f = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(probe_nocow.join("probe.bin"))
                .unwrap();
            rustix::fs::ioctl_ficlone(&dst_f, &src_f).is_err()
        };

        if probe_incompat {
            let donor = s.path("donor");
            let target_req = s.path("target_req");
            let target_fb = s.path("target_fb");
            write_file(donor.join("a"), &donor_bytes);
            for t in [&target_req, &target_fb] {
                fs::create_dir(t).unwrap();
                assert!(
                    Command::new("chattr")
                        .arg("+C")
                        .arg(t)
                        .status()
                        .unwrap()
                        .success()
                );
                write_file(t.join("a/old.txt"), b"btrfs-collapse-old-child");
            }
            let req_dir_ino = fs::symlink_metadata(target_req.join("a")).unwrap().ino();
            let req_child_ino = fs::symlink_metadata(target_req.join("a/old.txt"))
                .unwrap()
                .ino();

            // 2a. ReflinkRequired fails PreRetirement in sibling stage -> T/a completely untouched!
            let req_rep = SyncStream::bind(
                ObserveAll::paired_only(),
                MirrorEffectPolicy::default(),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target_req,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkRequired,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            let lane = &req_rep.lanes[0];
            assert!(matches!(lane.outcome, LaneOutcome::Failed { .. }));
            let err = lane
                .primary_effect_error
                .as_ref()
                .expect("primary_effect_error");
            assert_eq!(err.stage, "reflink_file");
            assert_eq!(err.side, FailureSide::Target);
            assert_eq!(err.disposition, FailureDisposition::PreRetirement);
            assert!(err.secondary.is_empty());
            assert_eq!(lane.accounting.progress.files_removed, 0);
            assert_eq!(lane.accounting.progress.directories_removed, 0);
            assert_eq!(lane.accounting.progress.files_reflinked, 0);
            assert_eq!(lane.accounting.progress.files_copied, 0);
            assert_eq!(lane.accounting.visible_completed, 0);
            assert!(target_req.join("a").is_dir());
            assert_eq!(
                fs::symlink_metadata(target_req.join("a")).unwrap().ino(),
                req_dir_ino
            );
            assert_eq!(
                fs::symlink_metadata(target_req.join("a/old.txt"))
                    .unwrap()
                    .ino(),
                req_child_ino
            );
            assert_eq!(
                fs::read(target_req.join("a/old.txt")).unwrap(),
                b"btrfs-collapse-old-child"
            );
            assert_no_stage_artifacts(&target_req);

            // 2b. Positive control: ReflinkOrCopy falls back to copy in the sibling stage and completes collapse.
            let fb_rep = SyncStream::bind(
                ObserveAll::paired_only(),
                MirrorEffectPolicy::default(),
                &donor,
                vec![StreamLaneSpec::writer(
                    &target_fb,
                    ScopeOptions {
                        copy_policy: CopyPolicy::ReflinkOrCopy,
                        ..ScopeOptions::default()
                    },
                )],
                SyncStreamConfig::default(),
            )
            .unwrap()
            .run_to_completion()
            .unwrap();

            assert_eq!(fb_rep.lanes[0].outcome, LaneOutcome::Completed);
            assert_eq!(fb_rep.lanes[0].accounting.progress.files_removed, 1);
            assert_eq!(fb_rep.lanes[0].accounting.progress.directories_removed, 1);
            assert_eq!(fb_rep.lanes[0].accounting.progress.files_copied, 1);
            assert_eq!(fb_rep.lanes[0].accounting.progress.files_reflinked, 0);
            assert_eq!(fb_rep.lanes[0].accounting.visible_completed, 3);
            assert_eq!(fs::read(target_fb.join("a")).unwrap(), donor_bytes);
            assert_no_stage_artifacts(&target_fb);
        } else {
            eprintln!(
                "SKIPPED: host filesystem/chattr does not exhibit Btrfs +C no-CoW FICLONE incompatibility"
            );
        }
    }

    // 3. Simulated late stage-prep failure (`inject_clone_error`) over `T/a/old.txt`:
    //    `PreRetirement`, `FailureSide::Target`, `T/a` & `T/a/old.txt` untouched, 0 removals, 0 installs, 0 residue.
    {
        let s = Scratch::new("d3-collapse-late-stage-prep-fail");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("a"), b"donor-bytes");
        write_file(target.join("a/old.txt"), b"surviving-child");
        let orig_dir_ino = fs::symlink_metadata(target.join("a")).unwrap().ino();
        let orig_child_ino = fs::symlink_metadata(target.join("a/old.txt"))
            .unwrap()
            .ino();

        let faults = StreamFaults::new();
        faults.inject_clone_error("a", "simulated late stage preparation error");

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        assert!(matches!(lane.outcome, LaneOutcome::Failed { .. }));
        let err = lane
            .primary_effect_error
            .as_ref()
            .expect("primary_effect_error");
        assert_eq!(err.kind, EffectErrorKind::InjectedFault);
        assert_eq!(err.side, FailureSide::Target);
        assert_eq!(err.disposition, FailureDisposition::PreRetirement);
        assert_eq!(lane.accounting.progress.files_removed, 0);
        assert_eq!(lane.accounting.progress.directories_removed, 0);
        assert_eq!(lane.accounting.progress.files_copied, 0);
        assert_eq!(lane.accounting.visible_completed, 0);
        assert!(target.join("a").is_dir());
        assert_eq!(
            fs::symlink_metadata(target.join("a")).unwrap().ino(),
            orig_dir_ino
        );
        assert_eq!(
            fs::symlink_metadata(target.join("a/old.txt"))
                .unwrap()
                .ino(),
            orig_child_ino
        );
        assert_eq!(
            fs::read(target.join("a/old.txt")).unwrap(),
            b"surviving-child"
        );
        assert_no_stage_artifacts(&target);
    }

    // 4. Late publish/rename failure after removal for BOTH regular file and symlink collapse:
    //    removals credited, `RetiredUnfilled`, 0 installs, 0 stage residue.
    for is_symlink in [false, true] {
        let s = Scratch::new(if is_symlink {
            "d3-collapse-publish-fail-symlink"
        } else {
            "d3-collapse-publish-fail-file"
        });
        let donor = s.path("donor");
        let target = s.path("target");
        fs::create_dir_all(&donor).unwrap();
        if is_symlink {
            symlink("collapse-link-target", donor.join("a")).unwrap();
        } else {
            write_file(donor.join("a"), b"collapse-file-payload");
        }
        write_file(target.join("a/old.txt"), b"removed-before-publish");

        let faults = StreamFaults::new();
        faults.inject_publish_error("a", "simulated post-removal publish failure");

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    faults,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        assert!(matches!(lane.outcome, LaneOutcome::Failed { .. }));
        let err = lane
            .primary_effect_error
            .as_ref()
            .expect("primary_effect_error");
        assert_eq!(err.stage, "publish");
        assert_eq!(err.side, FailureSide::Target);
        assert_eq!(err.disposition, FailureDisposition::RetiredUnfilled);
        assert!(err.secondary.is_empty());
        assert_eq!(lane.accounting.progress.files_removed, 1);
        assert_eq!(lane.accounting.progress.directories_removed, 1);
        assert_eq!(lane.accounting.progress.files_copied, 0);
        assert_eq!(lane.accounting.progress.files_reflinked, 0);
        assert_eq!(lane.accounting.progress.symlinks_created, 0);
        assert_eq!(lane.accounting.visible_completed, 2);
        assert!(!target.join("a").exists());
        assert_no_stage_artifacts(&target);
    }

    // 5. Positive controls:
    //    5a. Read-only (`0444`) regular file with explicit mtime & `user.*` xattrs collapsing a
    //        nested `0550` directory.
    //    5b. Symlink collapsing a directory.
    //    5c. Pre-existing lookalike/colliding `.diff-dirs-leaf-<pid>-*` sibling files preserved
    //        untouched (same inode & bytes) with 0 leaked stage residue.
    {
        use diff_dirs_transfer_sync::{
            XattrNamespace, XattrObservation, XattrSet, XattrSyncPolicy,
        };
        use diff_dirs_tree_inspect::read_xattrs_nofollow;

        let s = Scratch::new("d3-collapse-positive-controls");
        let donor = s.path("donor");
        let target = s.path("target");

        // 5a: read-only 0444 file + explicit mtime + xattrs (when supported by scratch fs).
        let file_bytes = b"collapsed-readonly-file-with-xattrs";
        write_file(donor.join("a"), file_bytes);
        let desired_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_123_456);
        let xattr_supported = {
            #[cfg(target_os = "linux")]
            {
                use std::ffi::CString;
                use std::os::unix::ffi::OsStrExt;
                let c_path = CString::new(donor.join("a").as_os_str().as_bytes()).unwrap();
                let c_name = CString::new("user.d3_collapse").unwrap();
                let val = b"preserved-xattr";
                let rc = unsafe {
                    libc::lsetxattr(
                        c_path.as_ptr(),
                        c_name.as_ptr(),
                        val.as_ptr().cast::<libc::c_void>(),
                        val.len(),
                        0,
                    )
                };
                rc == 0
            }
            #[cfg(not(target_os = "linux"))]
            {
                false
            }
        };
        fs::File::options()
            .write(true)
            .open(donor.join("a"))
            .unwrap()
            .set_modified(desired_mtime)
            .unwrap();
        set_mode(donor.join("a"), 0o444);
        write_file(target.join("a/sub/old.txt"), b"old-nested");
        set_mode(target.join("a/sub"), 0o550);

        // 5b: symlink over directory.
        symlink("rel/collapse-target", donor.join("sym")).unwrap();
        write_file(target.join("sym/old.txt"), b"old-under-sym");

        // 5c: pre-existing colliding lookalike `.diff-dirs-leaf-<pid>-*` files present on BOTH
        //     sides (same bytes + mtime -> Equal) so full mirror keeps them untouched!
        let pid = std::process::id();
        let lookalike_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_111);
        let mut lookalike_inos = Vec::new();
        for seq in 0..16 {
            let name = format!(".diff-dirs-leaf-{pid}-{seq}");
            write_file(donor.join(&name), b"legitimate-lookalike");
            write_file(target.join(&name), b"legitimate-lookalike");
            fs::File::options()
                .write(true)
                .open(donor.join(&name))
                .unwrap()
                .set_modified(lookalike_mtime)
                .unwrap();
            fs::File::options()
                .write(true)
                .open(target.join(&name))
                .unwrap()
                .set_modified(lookalike_mtime)
                .unwrap();
            lookalike_inos.push((
                name,
                fs::symlink_metadata(target.join(format!(".diff-dirs-leaf-{pid}-{seq}")))
                    .unwrap()
                    .ino(),
            ));
        }

        let xattr_policy = if xattr_supported {
            XattrSyncPolicy::Require(XattrNamespace::UserOnly)
        } else {
            XattrSyncPolicy::Disabled
        };

        let report = SyncStream::bind(
            ObserveAll::paired_only(),
            MirrorEffectPolicy::default().with_xattr_policy(xattr_policy),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    copy_policy: CopyPolicy::ReflinkOrCopy,
                    xattr_policy,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        set_mode(donor.join("a"), 0o644);
        let lane = &report.lanes[0];
        assert_eq!(lane.outcome, LaneOutcome::Completed);
        assert_eq!(
            lane.accounting.staging_slots_created, 2,
            "1 stage slot per collapse"
        );
        assert_eq!(lane.accounting.progress.files_removed, 2);
        assert_eq!(lane.accounting.progress.directories_removed, 3);
        assert_eq!(
            lane.accounting.progress.files_copied + lane.accounting.progress.files_reflinked,
            1
        );
        assert_eq!(lane.accounting.progress.symlinks_created, 1);
        assert_eq!(lane.accounting.visible_completed, 7);

        // Verify 5a: regular file mode 0444, exact bytes, mtime, and xattrs!
        assert!(target.join("a").is_file());
        assert_eq!(get_mode(target.join("a")), 0o444);
        assert_eq!(fs::read(target.join("a")).unwrap(), file_bytes);
        assert_eq!(
            fs::symlink_metadata(target.join("a"))
                .unwrap()
                .modified()
                .unwrap(),
            desired_mtime
        );
        if xattr_supported {
            assert_eq!(
                read_xattrs_nofollow(&target.join("a"), XattrNamespace::UserOnly).unwrap(),
                XattrObservation::Supported(XattrSet::new([(
                    b"user.d3_collapse".as_slice(),
                    b"preserved-xattr".as_slice()
                )]))
            );
        }
        set_mode(target.join("a"), 0o644);

        // Verify 5b: symlink target exact!
        assert_eq!(
            fs::read_link(target.join("sym")).unwrap(),
            Path::new("rel/collapse-target")
        );

        // Verify 5c: every pre-existing lookalike untouched (same inode & bytes), and zero
        //            extra `.diff-dirs-*` entries exist in `target`!
        let mut expected_names: std::collections::BTreeSet<String> =
            ["a", "sym"].into_iter().map(str::to_owned).collect();
        for (name, orig_ino) in &lookalike_inos {
            assert_eq!(
                fs::symlink_metadata(target.join(name)).unwrap().ino(),
                *orig_ino,
                "lookalike {name} inode MUST be preserved untouched"
            );
            assert_eq!(
                fs::read(target.join(name)).unwrap(),
                b"legitimate-lookalike"
            );
            expected_names.insert(name.clone());
        }
        let actual_names: std::collections::BTreeSet<String> = fs::read_dir(&target)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            actual_names, expected_names,
            "zero leaked stage residue allowed"
        );
    }
}

/// Regression (`G-N1`): `SelectionBuilder::preview` and `SyncStream` execution MUST agree on
/// narrowed-manifest `Collapse` authority — both refuse with `EffectErrorKind::Refused` when a
/// manifest narrows focus at or below the collapsed directory, and both allow `Collapse` on the
/// unrestricted `PhysicalSubtree` control.
#[test]
fn g_n1_preview_and_execution_agree_on_narrowed_manifest_collapse() {
    use diff_dirs_tree_compare::{LaneSpec, Step, Walker};
    use diff_dirs_tree_inspect::observation::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    let s = Scratch::new("w4-g-n1-preview-collapse");
    let donor = s.path("donor");
    write_file(donor.join("pkg"), b"donor-file-bytes-unrestricted");

    // 1. Narrowed descendant under `pkg/sub`: BOTH preview AND execution refuse pre-mutation.
    {
        let target = s.path("target-narrowed");
        write_file(target.join("pkg/sub/keep.txt"), b"protected-bytes");
        write_file(target.join("pkg/sub/other.txt"), b"other-bytes");

        let manifest = BTreeMap::from([
            (
                PathBuf::new(),
                DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("pkg", true, true)]),
            ),
            (PathBuf::from("pkg"), DeclaredDirectory::PhysicalSubtree),
            (
                PathBuf::from("pkg/sub"),
                DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("keep.txt", true, true)]),
            ),
        ]);

        // Preview via `Walker` + `SelectionBuilder::preview`:
        let mut walker: Walker<_, (), ()> = Walker::bind_roots_with_config(
            ObserveAll::including_one_sided(),
            &donor,
            vec![LaneSpec::new(&target)],
            WalkerConfig {
                input: DirectoryInput::manifest(manifest.clone()),
                ..WalkerConfig::default()
            },
        )
        .unwrap();
        let mirror = MirrorEffectPolicy::default();
        let mut saw_preview_err = None;
        while let Some(step) = walker.next_step().unwrap() {
            if let Step::Group(mut visit) = step {
                let lane = visit.lane_mut(0).unwrap();
                saw_preview_err = SelectionBuilder::preview(lane, &mirror).err();
                break;
            }
        }
        let preview_err = saw_preview_err.expect("preview MUST refuse narrowed manifest collapse");
        assert_eq!(preview_err.kind, EffectErrorKind::Refused);
        assert!(
            preview_err.to_string().contains("narrowed manifest focus"),
            "unexpected preview error: {preview_err}"
        );

        // Execution via `SyncStream`:
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: DirectoryInput::manifest(manifest),
                    ..WalkerConfig::default()
                },
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert!(matches!(
            report.lanes[0].outcome,
            LaneOutcome::Failed { .. }
        ));
        assert_eq!(
            report.lanes[0]
                .primary_effect_error
                .as_ref()
                .map(|e| &e.kind),
            Some(&EffectErrorKind::Refused)
        );
        assert_eq!(
            fs::read(target.join("pkg/sub/keep.txt")).unwrap(),
            b"protected-bytes"
        );
        assert_eq!(
            fs::read(target.join("pkg/sub/other.txt")).unwrap(),
            b"other-bytes"
        );
    }

    // 2. Unrestricted `PhysicalSubtree` control: BOTH preview AND execution permit `Collapse`.
    {
        let target = s.path("target-unrestricted");
        write_file(target.join("pkg/sub/keep.txt"), b"removable-bytes");

        let manifest = BTreeMap::from([
            (
                PathBuf::new(),
                DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("pkg", true, true)]),
            ),
            (PathBuf::from("pkg"), DeclaredDirectory::PhysicalSubtree),
        ]);

        let mut walker: Walker<_, (), ()> = Walker::bind_roots_with_config(
            ObserveAll::including_one_sided(),
            &donor,
            vec![LaneSpec::new(&target)],
            WalkerConfig {
                input: DirectoryInput::manifest(manifest.clone()),
                ..WalkerConfig::default()
            },
        )
        .unwrap();
        let mirror = MirrorEffectPolicy::default();
        let mut planned_ops = Vec::new();
        while let Some(step) = walker.next_step().unwrap() {
            if let Step::Group(mut visit) = step {
                let lane = visit.lane_mut(0).unwrap();
                let preview = SelectionBuilder::preview(lane, &mirror)
                    .expect("unrestricted collapse preview must succeed");
                planned_ops = preview.ops;
                break;
            }
        }
        assert_eq!(planned_ops, vec![(0, PlannedAction::Collapse)]);

        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: DirectoryInput::manifest(manifest),
                    ..WalkerConfig::default()
                },
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
        assert!(target.join("pkg").is_file());
        assert_eq!(
            fs::read(target.join("pkg")).unwrap(),
            b"donor-file-bytes-unrestricted"
        );
    }
}

/// Regression (`G-N2`): When a lane fails inside a focused directory before `Step::Finish`,
/// `Step::Cleanup` MUST preserve `focused_scope` into `observed.scoped` so the failed lane
/// reports `state == ScanState::Failed`, `scoped == true`, and `is_clean() == false`.
#[test]
fn g_n2_step_cleanup_preserves_focused_scope_when_lane_fails_inside_focused_dir() {
    use diff_dirs_tree_compare::ScanState;
    use diff_dirs_tree_inspect::observation::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    let s = Scratch::new("w4-g-n2-cleanup-scoped");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("docs/fail.txt"), b"new-donor-bytes");
    write_file(target.join("docs/fail.txt"), b"old-target-bytes");
    write_file(target.join("docs/local_unseen.txt"), b"untouched-local");

    // Force a deterministic refusal inside the focused `docs/` directory without relying on
    // root-bypassable file permissions: fail `select()` on `docs/fail.txt`.
    struct FailInsideFocusedDir;
    impl EffectPolicy<()> for FailInsideFocusedDir {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let rel = builder.entry(idx).rel.to_path_buf();
                if rel == Path::new("docs/fail.txt") {
                    return Err(EffectError::refused(
                        "select",
                        &rel,
                        "injected failure inside focused dir",
                    ));
                }
                if builder.entry_summary(idx).target_kind == Available::Present(Kind::Directory) {
                    builder.traverse_dir(idx, ())?;
                } else {
                    builder.keep(idx)?;
                }
            }
            Ok(())
        }
    }

    let manifest = BTreeMap::from([
        (PathBuf::new(), DeclaredDirectory::PhysicalSubtree),
        (
            PathBuf::from("docs"),
            DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("fail.txt", true, true)]),
        ),
    ]);

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        FailInsideFocusedDir,
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig {
            walker: WalkerConfig {
                input: DirectoryInput::manifest(manifest),
                ..WalkerConfig::default()
            },
            collect_observed_summary: true,
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let lane = &report.lanes[0];
    assert!(matches!(lane.outcome, LaneOutcome::Failed { .. }));
    let obs = lane
        .observed
        .as_ref()
        .expect("observed summary must be collected");
    assert_eq!(obs.state, ScanState::Failed);
    assert!(
        obs.scoped,
        "Step::Cleanup MUST preserve focused_scope into observed.scoped on failure inside focused dir"
    );
    assert!(
        !obs.is_clean(),
        "failed focused lane must never report is_clean()"
    );
}

/// Regression (`diffdir-tree-coordinated-coverage`):
/// Replays `adr-continuation0`'s exact witness (physical paired `docs/` where only the receiver
/// has `docs/local`):
/// 1. Reader with `ShapeDecision.default_descent = None` on `docs/`: uninterrupted, live
///    `report_snapshot()`, and `PartsV7` pause/resume after root (and across sibling cuts) MUST
///    all agree on `Coverage::Partial { pruned_children: 0 }`, `observed.scoped == true`,
///    `observed.stopped_paired == 1`, `observed.is_clean() == false`, `caller_pruned_children == 0`,
///    and `policy.satisfied == true` (scoped job).
/// 2. Writer calling `builder.keep(i)` on paired `docs/` (with `default_descent` available):
///    uninterrupted, live `report_snapshot()` (mid-stream even after sibling finishes AND post-finish),
///    and `PartsV7` pause/resume MUST all agree on `Coverage::Partial { pruned_children: 0 }`,
///    `observed.scoped == true`, `observed.stopped_paired == 1`, `observed.is_clean() == false`,
///    `docs/local` untouched, `caller_pruned_children == 0`, and `policy.satisfied == true` —
///    distinct from `prune_pending_children()` which increments `pruned_children` &
///    `caller_pruned_children` and sets `policy.satisfied == false`.
/// 3. `names()`-excluded paired `docs/` cannot certify `Complete` or `is_clean() == true` either.
/// 4. Positive controls:
///    - Normal descent on the `docs/local` fixture visits 2 dirs and detects `docs/local` (`different == 1`,
///      `files.removed == 1`, `is_clean() == false`).
///    - Normal descent on genuinely identical trees (`docs/a` equal, no `docs/local`) STILL reports
///      `Coverage::Complete`, `observed.scoped == false`, `observed.stopped_paired == 0`,
///      `observed.is_clean() == true`, and `policy.satisfied == true`.
#[test]
fn p0_coordinated_coverage_never_certifies_unvisited_paired_subtree() {
    use diff_dirs_tree_compare::ScanState;
    use std::time::{Duration, SystemTime};

    let s = Scratch::new("p0-coordinated-coverage");
    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);

    let set_mtime = |path: &Path| {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    };

    let make_witness = |tag: &str, with_sibling: bool, with_local: bool| -> (PathBuf, PathBuf) {
        let donor = s.path(&format!("{tag}_donor"));
        let target = s.path(&format!("{tag}_target"));
        for root in [&donor, &target] {
            write_file(root.join("docs/a"), b"same-a");
            set_mtime(&root.join("docs/a"));
            if with_sibling {
                write_file(root.join("zzz/z"), b"same-z");
                set_mtime(&root.join("zzz/z"));
            }
        }
        if with_local {
            write_file(target.join("docs/local"), b"receiver-only");
        }
        (donor, target)
    };

    // Reader policy: delegates to ObserveAll but sets `default_descent = None` on paired `docs/`.
    #[derive(Clone, Copy)]
    struct ReaderStopDocs;
    impl ObservationPolicy for ReaderStopDocs {
        type Context = ();
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            ObserveAll::including_one_sided().bind_root(root)
        }
        fn shape(&self, ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
            let mut d = ObserveAll::including_one_sided().shape(ctx, input)?;
            if input.parent_rel.as_os_str().is_empty() && input.name == OsStr::new("docs") {
                d.default_descent = None;
            }
            Ok(d)
        }
        fn policy_descriptor(&self) -> Option<String> {
            Some("test.reader-stop-docs.v1".to_owned())
        }
    }

    // Writer policy: delegates to MirrorEffectPolicy except calls `builder.keep(i)` on paired `docs/`
    // even when `default_descent` IS available!
    #[derive(Clone, Copy)]
    struct WriterKeepDocs;
    impl EffectPolicy<()> for WriterKeepDocs {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            if !builder.relative().as_os_str().is_empty() {
                return MirrorEffectPolicy::default().select(builder);
            }
            for idx in 0..builder.len() {
                let name = builder.entry(idx).name.to_os_string();
                let summary = builder.entry_summary(idx);
                if name == OsStr::new("docs") && summary.is_paired_directory() {
                    assert!(
                        builder.default_descent(idx).is_some(),
                        "witness requires default_descent to be available when writer calls builder.keep(i)"
                    );
                    builder.keep(idx)?;
                } else if summary.is_paired_directory() {
                    builder.keep_dir(idx, (), None)?;
                } else {
                    builder.keep(idx)?;
                }
            }
            Ok(())
        }
        fn policy_descriptor(&self) -> Option<String> {
            Some("test.writer-keep-docs.v1".to_owned())
        }
    }

    // -------------------------------------------------------------------------
    // 1. Reader with `ShapeDecision.default_descent = None` on `docs/`:
    //    uninterrupted, live `report_snapshot()`, and `PartsV7` resume after root!
    // -------------------------------------------------------------------------
    let (r_donor, r_target) = make_witness("ro_unint", false, true);
    let mut ro_stream = SyncStream::bind(
        ReaderStopDocs,
        MirrorEffectPolicy::default(),
        &r_donor,
        vec![StreamLaneSpec::read_only(&r_target)],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap();

    // Step 1: root GroupVisit commits (docs stopped -> 0 pending children; root still open!).
    assert!(ro_stream.step_once().unwrap());
    let ro_mid = ro_stream.report_snapshot();
    let ro_mid_lane = &ro_mid.lanes[0];
    assert_eq!(ro_mid_lane.outcome, LaneOutcome::Active);
    assert_eq!(
        ro_mid_lane.last_coverage,
        Some(Coverage::Partial { pruned_children: 0 }),
        "live mid-stream report_snapshot must already report Coverage::Partial after stopped paired dir"
    );
    assert_eq!(ro_mid_lane.accounting.caller_pruned_children, 0);
    let ro_mid_obs = ro_mid_lane.observed.as_ref().expect("ro mid observed");
    assert_eq!(ro_mid_obs.state, ScanState::Incomplete);
    assert!(ro_mid_obs.scoped);
    assert_eq!(ro_mid_obs.stopped_paired, 1);
    assert_eq!(ro_mid_obs.examined_directories, 1);
    assert!(!ro_mid_obs.is_clean());

    // Step 2: root Step::Finish completes.
    assert!(ro_stream.step_once().unwrap());
    assert!(!ro_stream.step_once().unwrap());
    let ro_live_done = ro_stream.report_snapshot();
    let ro_terminal = ro_stream.into_report();

    for (label, rep) in [
        ("ro_live_done", &ro_live_done),
        ("ro_terminal", &ro_terminal),
    ] {
        let lane = &rep.lanes[0];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "{label}");
        assert_eq!(
            lane.last_coverage,
            Some(Coverage::Partial { pruned_children: 0 }),
            "{label}"
        );
        assert_eq!(lane.accounting.caller_pruned_children, 0, "{label}");
        assert!(
            lane.accounting.policy.satisfied,
            "{label}: scoped read-only stop may satisfy"
        );
        let obs = lane.observed.as_ref().expect("ro observed");
        assert_eq!(obs.state, ScanState::Complete, "{label}");
        assert!(obs.scoped, "{label}");
        assert_eq!(obs.stopped_paired, 1, "{label}");
        assert_eq!(obs.examined_directories, 1, "{label}");
        assert!(!obs.is_complete(), "{label}");
        assert!(!obs.is_clean(), "{label}");
    }
    assert!(r_target.join("docs/local").exists());

    // Reader PartsV7 pause/resume right after root GroupVisit (before root Step::Finish):
    #[cfg(feature = "experimental-continuation")]
    {
        let (r_p_donor, r_p_target) = make_witness("ro_pause", false, true);
        let mut ro_q = QuiescentSync::bind(
            ReaderStopDocs,
            MirrorEffectPolicy::default(),
            &r_p_donor,
            vec![StreamLaneSpec::read_only(&r_p_target)],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap();
        assert!(ro_q.step_once().unwrap()); // Root committed, docs stopped.
        let PauseStatus::Paused(ro_parts) = ro_q.pause().unwrap() else {
            panic!("expected quiescent pause after root");
        };
        assert_eq!(ro_parts.frames[0].lanes[0].stopped_paired_children, 1);
        let ro_decoded: PartsV7<()> =
            serde_json::from_str(&serde_json::to_string(&ro_parts).unwrap()).unwrap();
        let ro_resumed = QuiescentSync::resume(
            ro_decoded,
            ReaderStopDocs,
            MirrorEffectPolicy::default(),
            WalkerConfig::default(),
        )
        .unwrap();
        let ro_resumed_mid = ro_resumed.report_snapshot();
        assert_eq!(
            ro_resumed_mid.lanes[0].last_coverage,
            Some(Coverage::Partial { pruned_children: 0 })
        );
        assert_eq!(
            ro_resumed_mid.lanes[0]
                .observed
                .as_ref()
                .unwrap()
                .stopped_paired,
            1
        );
        assert!(ro_resumed_mid.lanes[0].observed.as_ref().unwrap().scoped);
        let ro_resumed_done = ro_resumed.run_to_completion().unwrap();
        assert_eq!(
            ro_resumed_done.lanes[0].last_coverage,
            ro_terminal.lanes[0].last_coverage
        );
        assert_eq!(
            ro_resumed_done.lanes[0].observed,
            ro_terminal.lanes[0].observed
        );
        assert_eq!(
            ro_resumed_done.lanes[0].accounting.policy.satisfied,
            ro_terminal.lanes[0].accounting.policy.satisfied
        );
        assert_eq!(
            ro_resumed_done.lanes[0].accounting.caller_pruned_children,
            0
        );
    }

    // -------------------------------------------------------------------------
    // 2. Writer calling `builder.keep(i)` on paired `docs/` (with sibling `zzz/`
    //    so we also verify mid-stream snapshot AFTER `zzz/` finishes NEVER flashes Complete
    //    and EVERY legal PartsV7 cut agrees with uninterrupted!):
    // -------------------------------------------------------------------------
    let (w_donor, w_target) = make_witness("w_keep_unint", true, true);
    let mut w_stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        WriterKeepDocs,
        &w_donor,
        vec![StreamLaneSpec::writer(&w_target, ScopeOptions::default())],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap();

    let mut total_w_steps = 0usize;
    while w_stream.step_once().unwrap() {
        total_w_steps += 1;
        let snap = w_stream.report_snapshot();
        let lane = &snap.lanes[0];
        assert_eq!(
            lane.last_coverage,
            Some(Coverage::Partial { pruned_children: 0 }),
            "writer live report_snapshot at step {total_w_steps} must NEVER report Complete"
        );
        assert_eq!(
            lane.accounting.caller_pruned_children, 0,
            "step {total_w_steps}"
        );
        let obs = lane.observed.as_ref().expect("writer observed");
        assert!(obs.scoped, "step {total_w_steps}");
        assert_eq!(obs.stopped_paired, 1, "step {total_w_steps}");
        assert!(!obs.is_clean(), "step {total_w_steps}");
    }
    assert!(
        total_w_steps >= 4,
        "expected root, zzz, zzz-finish, root-finish; got {total_w_steps}"
    );
    let w_live_done = w_stream.report_snapshot();
    let w_terminal = w_stream.into_report();

    for (label, rep) in [("w_live_done", &w_live_done), ("w_terminal", &w_terminal)] {
        let lane = &rep.lanes[0];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "{label}");
        assert_eq!(
            lane.last_coverage,
            Some(Coverage::Partial { pruned_children: 0 }),
            "{label}"
        );
        assert_eq!(lane.accounting.caller_pruned_children, 0, "{label}");
        assert!(
            lane.accounting.policy.satisfied,
            "{label}: deliberate writer keep() on paired dir may satisfy a scoped job"
        );
        let obs = lane.observed.as_ref().expect("writer observed");
        assert_eq!(obs.state, ScanState::Complete, "{label}");
        assert!(obs.scoped, "{label}");
        assert_eq!(obs.stopped_paired, 1, "{label}");
        assert_eq!(
            obs.examined_directories, 2,
            "{label}: root + zzz (not docs)"
        );
        assert!(!obs.is_complete(), "{label}");
        assert!(!obs.is_clean(), "{label}");
    }
    assert_eq!(
        fs::read(w_target.join("docs/local")).unwrap(),
        b"receiver-only"
    );

    // Replay EVERY legal PartsV7 cut (0..=total_w_steps) for WriterKeepDocs!
    #[cfg(feature = "experimental-continuation")]
    for cut in 0..=total_w_steps {
        let (cd, ct) = make_witness(&format!("w_keep_cut_{cut}"), true, true);
        let mut q = QuiescentSync::bind(
            ObserveAll::including_one_sided(),
            WriterKeepDocs,
            &cd,
            vec![StreamLaneSpec::writer(&ct, ScopeOptions::default())],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap();
        for _ in 0..cut {
            assert!(q.step_once().unwrap());
        }
        let PauseStatus::Paused(parts) = q.pause().unwrap() else {
            panic!("cut {cut} must be quiescent");
        };
        let decoded: PartsV7<()> =
            serde_json::from_str(&serde_json::to_string(&parts).unwrap()).unwrap();
        let resumed = QuiescentSync::resume(
            decoded,
            ObserveAll::including_one_sided(),
            WriterKeepDocs,
            WalkerConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        let got = &resumed.lanes[0];
        let exp = &w_terminal.lanes[0];
        assert_eq!(got.outcome, exp.outcome, "writer cut {cut}");
        assert_eq!(got.last_coverage, exp.last_coverage, "writer cut {cut}");
        assert_eq!(
            got.accounting.policy.satisfied, exp.accounting.policy.satisfied,
            "writer cut {cut}"
        );
        assert_eq!(got.accounting.caller_pruned_children, 0, "writer cut {cut}");
        assert_eq!(got.observed, exp.observed, "writer cut {cut}");
        assert_eq!(
            fs::read(ct.join("docs/local")).unwrap(),
            b"receiver-only",
            "writer cut {cut}"
        );
    }
    #[cfg(not(feature = "experimental-continuation"))]
    let _ = total_w_steps;

    // Contrast: explicit caller abandonment via `prune_pending_children(0)` on queued `docs/`
    // MUST withhold `policy.satisfied` AND increment `pruned_children` & `caller_pruned_children`.
    let (ap_donor, ap_target) = make_witness("w_prune_abandon", false, true);
    let mut ap_stream = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &ap_donor,
        vec![StreamLaneSpec::writer(&ap_target, ScopeOptions::default())],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap();
    assert!(ap_stream.step_once().unwrap()); // Root visits, queues `docs`
    assert_eq!(ap_stream.prune_pending_children(0), 1);
    let ap_mid = ap_stream.report_snapshot();
    assert_eq!(
        ap_mid.lanes[0].last_coverage,
        Some(Coverage::Partial { pruned_children: 1 })
    );
    assert_eq!(ap_mid.lanes[0].accounting.caller_pruned_children, 1);
    assert!(!ap_mid.lanes[0].accounting.policy.satisfied);
    let ap_done = ap_stream.run_to_completion().unwrap();
    assert_eq!(ap_done.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(
        ap_done.lanes[0].last_coverage,
        Some(Coverage::Partial { pruned_children: 1 })
    );
    assert_eq!(ap_done.lanes[0].accounting.caller_pruned_children, 1);
    assert!(
        !ap_done.lanes[0].accounting.policy.satisfied,
        "explicit caller abandonment via prune_pending_children MUST withhold policy.satisfied"
    );
    assert!(!ap_done.lanes[0].observed.as_ref().unwrap().is_clean());
    assert!(ap_target.join("docs/local").exists());

    // -------------------------------------------------------------------------
    // 3. `names()`-omitted paired `docs/` (deliberate policy exclusion) cannot
    //    certify Complete or is_clean() == true on either reader or writer!
    // -------------------------------------------------------------------------
    #[derive(Clone, Copy)]
    struct ExcludePairedDocsObs;
    impl ObservationPolicy for ExcludePairedDocsObs {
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

    let (ex_donor, ex_target_w) = make_witness("excl_paired", false, true);
    let (_, ex_target_ro) = make_witness("excl_paired_ro", false, true);
    let mut ex_stream = SyncStream::bind(
        ExcludePairedDocsObs,
        MirrorEffectPolicy::default(),
        &ex_donor,
        vec![
            StreamLaneSpec::writer(&ex_target_w, ScopeOptions::default()),
            StreamLaneSpec::read_only(&ex_target_ro),
        ],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap();
    assert!(ex_stream.step_once().unwrap());
    let ex_mid = ex_stream.report_snapshot();
    for (idx, label) in [(0, "excl_w_mid"), (1, "excl_ro_mid")] {
        assert_eq!(
            ex_mid.lanes[idx].last_coverage,
            Some(Coverage::Partial { pruned_children: 1 }),
            "{label}"
        );
        assert!(
            !ex_mid.lanes[idx].observed.as_ref().unwrap().is_clean(),
            "{label}"
        );
    }
    let ex_done = ex_stream.run_to_completion().unwrap();
    for (idx, label) in [(0, "excl_w_done"), (1, "excl_ro_done")] {
        let lane = &ex_done.lanes[idx];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "{label}");
        assert_eq!(
            lane.last_coverage,
            Some(Coverage::Partial { pruned_children: 1 }),
            "{label}"
        );
        assert_eq!(lane.accounting.caller_pruned_children, 0, "{label}");
        assert!(lane.accounting.policy.satisfied, "{label}");
        let obs = lane.observed.as_ref().expect("excluded observed");
        assert_eq!(obs.excluded, 1, "{label}");
        assert!(!obs.is_complete(), "{label}");
        assert!(!obs.is_clean(), "{label}");
    }
    assert!(ex_target_w.join("docs/local").exists());
    assert!(ex_target_ro.join("docs/local").exists());

    // -------------------------------------------------------------------------
    // 4. Positive controls:
    //    4a. Normal descent on `docs/local` witness visits 2 dirs and detects `docs/local`.
    //    4b. Normal descent on genuinely identical trees (`docs/a` equal, no `docs/local`)
    //        STILL certifies `Coverage::Complete`, `scoped == false`, `stopped_paired == 0`,
    //        `is_clean() == true`, `policy.satisfied == true`!
    // -------------------------------------------------------------------------
    let (p1_donor, p1_target_w) = make_witness("pos_local_w", false, true);
    let (_, p1_target_ro) = make_witness("pos_local_ro", false, true);
    let p1_rep = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &p1_donor,
        vec![
            StreamLaneSpec::writer(&p1_target_w, ScopeOptions::default()),
            StreamLaneSpec::read_only(&p1_target_ro),
        ],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    for (idx, label) in [(0, "pos_local_w"), (1, "pos_local_ro")] {
        let lane = &p1_rep.lanes[idx];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "{label}");
        assert_eq!(lane.last_coverage, Some(Coverage::Complete), "{label}");
        assert!(lane.accounting.policy.satisfied, "{label}");
        assert_eq!(lane.accounting.caller_pruned_children, 0, "{label}");
        let obs = lane.observed.as_ref().expect("pos_local observed");
        assert_eq!(obs.examined_directories, 2, "{label}");
        assert_eq!(obs.stopped_paired, 0, "{label}");
        assert!(!obs.scoped, "{label}");
        assert!(obs.is_complete(), "{label}");
        assert!(!obs.is_clean(), "{label}");
        assert_eq!(obs.different, 1, "{label}");
        assert_eq!(obs.counts.files.removed, 1, "{label}");
    }
    assert!(!p1_target_w.join("docs/local").exists());
    assert!(p1_target_ro.join("docs/local").exists());

    let (p2_donor, p2_target_w) = make_witness("pos_clean_w", false, false);
    let (_, p2_target_ro) = make_witness("pos_clean_ro", false, false);
    #[cfg(feature = "experimental-continuation")]
    let p2_rep = {
        let mut p2_q = QuiescentSync::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &p2_donor,
            vec![
                StreamLaneSpec::writer(&p2_target_w, ScopeOptions::default()),
                StreamLaneSpec::read_only(&p2_target_ro),
            ],
            SyncStreamConfig::default().with_collect_observed_summary(true),
        )
        .unwrap();
        // Pause after root, resume, and verify genuine identical trees STILL certify Complete + is_clean()!
        assert!(p2_q.step_once().unwrap());
        let PauseStatus::Paused(p2_parts) = p2_q.pause().unwrap() else {
            panic!("expected quiescent pause on clean positive control");
        };
        assert_eq!(p2_parts.frames[0].lanes[0].stopped_paired_children, 0);
        assert_eq!(p2_parts.frames[0].lanes[1].stopped_paired_children, 0);
        let p2_decoded: PartsV7<()> =
            serde_json::from_str(&serde_json::to_string(&p2_parts).unwrap()).unwrap();
        QuiescentSync::resume(
            p2_decoded,
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            WalkerConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap()
    };
    #[cfg(not(feature = "experimental-continuation"))]
    let p2_rep = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &p2_donor,
        vec![
            StreamLaneSpec::writer(&p2_target_w, ScopeOptions::default()),
            StreamLaneSpec::read_only(&p2_target_ro),
        ],
        SyncStreamConfig::default().with_collect_observed_summary(true),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    for (idx, label) in [(0, "pos_clean_w"), (1, "pos_clean_ro")] {
        let lane = &p2_rep.lanes[idx];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "{label}");
        assert_eq!(lane.last_coverage, Some(Coverage::Complete), "{label}");
        assert!(lane.accounting.policy.satisfied, "{label}");
        assert_eq!(lane.accounting.caller_pruned_children, 0, "{label}");
        let obs = lane.observed.as_ref().expect("pos_clean observed");
        assert_eq!(obs.examined_directories, 2, "{label}");
        assert_eq!(obs.stopped_paired, 0, "{label}");
        assert!(!obs.scoped, "{label}");
        assert!(obs.is_complete(), "{label}");
        assert!(obs.is_clean(), "{label}");
    }
}

/// Regression control for `diffdir-tree-coordinated-manifest-cost`:
/// 1. Detached `SelectionBuilder::preview` after dropping `DirectoryInput` preserves exact
///    G-N1 narrowed-collapse refusal and unrestricted-collapse acceptance.
/// 2. An empty override at `a -> Exact([])` above a deeper request `a/x -> Exact([leaf])`
///    still reports `slot_has_requested_descendants == true` on a `RouteOnly` prefix (refusing
///    missing donor rather than silently earning satisfaction) while still refusing collapse on `a`.
#[test]
fn manifest_detached_preview_and_empty_override_above_deeper_request() {
    use diff_dirs_tree_inspect::{
        DeclaredDirectory, Execution, FocusedEntry, GroupLaneRequest, ObservationCounters,
        ObservationResources, observe_group,
    };
    use std::collections::BTreeMap;

    let s = Scratch::new("manifest_detached_preview");
    let resources = Arc::new(ObservationResources::default());

    // 1. Detached preview after dropping `DirectoryInput`:
    //    - narrowed at `a/sub -> Exact([])` => preview refuses `collapse` on `a`
    //    - unrestricted `"" -> PhysicalSubtree` => preview accepts `collapse` on `a`
    let donor_c = s.path("collapse_donor");
    let target_c = s.path("collapse_target");
    write_file(donor_c.join("a"), b"donor-leaf");
    write_file(target_c.join("a/sub/keep"), b"keep-bytes");

    for (label, narrowed) in [("narrowed", true), ("unrestricted", false)] {
        let mut obs = {
            let mut manifest = BTreeMap::new();
            manifest.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
            if narrowed {
                manifest.insert(PathBuf::from("a/sub"), DeclaredDirectory::Exact(Vec::new()));
            }
            let input = DirectoryInput::manifest(manifest);
            let counters = Arc::new(ObservationCounters::new(1));
            observe_group(
                &ObserveAll::including_one_sided(),
                &donor_c,
                Path::new(""),
                None,
                vec![GroupLaneRequest {
                    lane: 0,
                    sides: Sides::BOTH,
                    context: (),
                    target_root: &target_c,
                    target_route: None,
                }],
                &input,
                Execution::Sequential,
                Arc::clone(&resources),
                counters,
            )
            // `input` drops here before `SelectionBuilder::preview` runs!
        };
        assert!(obs.failed_lanes.is_empty(), "{label}");
        let lane = obs.group.lane_mut(0).unwrap();
        let policy = MirrorEffectPolicy::default();
        let preview = SelectionBuilder::preview(lane, &policy);
        if narrowed {
            let err = preview.expect_err("detached preview must refuse narrowed collapse");
            assert_eq!(err.kind, EffectErrorKind::Refused);
            assert_eq!(err.stage, "collapse");
            assert_eq!(err.relative, Path::new("a"));
        } else {
            let plan = preview.expect("detached preview must allow unrestricted collapse");
            assert_eq!(plan.ops.len(), 1);
            assert_eq!(plan.ops[0].1, PlannedAction::Collapse);
        }
        assert_eq!(
            std::fs::read(target_c.join("a/sub/keep")).unwrap(),
            b"keep-bytes"
        );
    }

    // 2. Empty override at `a -> Exact([])` above deeper request `a/x -> Exact([leaf])`:
    //    missing donor on `RouteOnly("a")` MUST refuse in BOTH writer execution AND
    //    detached `SelectionBuilder::preview` (never silently earning satisfaction).
    let donor_r = s.path("route_donor");
    let target_r_w = s.path("route_target_w");
    std::fs::create_dir_all(&donor_r).unwrap();
    write_file(target_r_w.join("a/x/leaf"), b"target-only");

    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("a", true, true)]),
    );
    manifest.insert(PathBuf::from("a"), DeclaredDirectory::Exact(Vec::new()));
    manifest.insert(
        PathBuf::from("a/x"),
        DeclaredDirectory::Exact(vec![DeclaredEntry {
            name: "leaf".into(),
            source_requested: true,
            target_requested: true,
        }]),
    );

    // 2a. Detached `SelectionBuilder::preview` after dropping `DirectoryInput`.
    {
        let mut obs = {
            let input = DirectoryInput::manifest(manifest.clone());
            let counters = Arc::new(ObservationCounters::new(1));
            observe_group(
                &ObserveAll::including_one_sided(),
                &donor_r,
                Path::new(""),
                None,
                vec![GroupLaneRequest {
                    lane: 0,
                    sides: Sides::BOTH,
                    context: (),
                    target_root: &target_r_w,
                    target_route: None,
                }],
                &input,
                Execution::Sequential,
                Arc::clone(&resources),
                counters,
            )
        };
        assert!(obs.failed_lanes.is_empty());
        let lane = obs.group.lane_mut(0).unwrap();
        let err = SelectionBuilder::preview(lane, &MirrorEffectPolicy::default())
            .expect_err("detached preview must refuse missing donor on RouteOnly prefix with deeper request beneath empty override");
        assert_eq!(err.kind, EffectErrorKind::Refused);
        assert_eq!(err.relative, Path::new("a"));
    }

    // 2b. Writer `SyncStream` execution.
    let mut cfg = SyncStreamConfig::default();
    cfg.walker.input = DirectoryInput::manifest(manifest);
    let rep = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor_r,
        vec![StreamLaneSpec::writer(&target_r_w, ScopeOptions::default())],
        cfg,
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let lane = &rep.lanes[0];
    assert!(
        matches!(lane.outcome, LaneOutcome::Failed { .. }),
        "writer must refuse missing donor on RouteOnly prefix with deeper request beneath empty override: {:?}",
        lane.outcome
    );
    let err = lane.primary_effect_error.as_ref().expect("effect error");
    assert_eq!(err.kind, EffectErrorKind::Refused);
    assert_eq!(err.relative, Path::new("a"));
    assert!(!lane.accounting.policy.satisfied);
    assert_eq!(
        std::fs::read(target_r_w.join("a/x/leaf")).unwrap(),
        b"target-only"
    );
}

/// Regression (`diffdir-tree-coordinated-repair-binding`): `SharingPolicy::EnsurePrivateInode`
/// works on EVERY Unix filesystem with ZERO `FIEMAP` probes — even without `--features
/// file-comparison` and under `CopyPolicy::Copy`! Privatizes unequal-length hardlinked targets
/// (64 B donor vs 63 B receiver under an `mtime`-only recipe) and `SameInode` donor hardlinks,
/// leaving outside aliases intact and performing 0 writes on the repeat run.
#[cfg(unix)]
#[test]
fn ensure_private_inode_privatizes_unequal_length_hardlinks_with_zero_fiemap_and_zero_repeat_writes()
 {
    use diff_dirs_transfer_sync::{DonorSharingCacheStats, SharingPolicy};
    use diff_dirs_tree_inspect::{ComparisonRecipe, StatChecks};
    use std::os::unix::fs::MetadataExt;
    use std::time::{Duration, SystemTime};

    struct MtimeOnlyObs;
    impl ObservationPolicy for MtimeOnlyObs {
        type Context = ();
        fn bind_root(
            &self,
            _root: diff_dirs_tree_inspect::RootBinding<'_>,
        ) -> Result<diff_dirs_tree_inspect::RootAdmission<()>, diff_dirs_tree_inspect::PolicyError>
        {
            Ok(diff_dirs_tree_inspect::RootAdmission::Enter {
                context: (),
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            _input: diff_dirs_tree_inspect::ShapeInput<'_>,
        ) -> Result<diff_dirs_tree_inspect::ShapeDecision<()>, diff_dirs_tree_inspect::PolicyError>
        {
            Ok(diff_dirs_tree_inspect::ShapeDecision::compare(
                ComparisonRecipe::stat(StatChecks::MTIME),
                diff_dirs_tree_inspect::SideDemands::default(),
            ))
        }
    }

    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    let set_mtime = |p: &Path| {
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    };

    for (label, replace_mode) in [
        ("direct", ReplaceMode::DirectReplace),
        ("staged", ReplaceMode::AtomicStagedReplace),
    ] {
        let s = Scratch::new(&format!("ensure-private-inode-{label}"));
        let donor = s.path("donor");
        let target = s.path("target");
        let outside = s.path("outside.bin");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();

        // 1. 64 B donor vs 63 B receiver hardlinked to outside alias (nlink == 2)
        write_file(donor.join("ext_linked"), &[b'd'; 64]);
        write_file(target.join("ext_linked"), &[b'r'; 63]);
        set_mtime(&donor.join("ext_linked"));
        set_mtime(&target.join("ext_linked"));
        fs::hard_link(target.join("ext_linked"), &outside).unwrap();
        let outside_ino = fs::symlink_metadata(&outside).unwrap().ino();

        // 2. SameInode hardlink directly to donor
        write_file(donor.join("same_inode"), &[b's'; 48]);
        set_mtime(&donor.join("same_inode"));
        fs::hard_link(donor.join("same_inode"), target.join("same_inode")).unwrap();
        let donor_same_ino = fs::symlink_metadata(donor.join("same_inode"))
            .unwrap()
            .ino();

        // 3. Already-private equal file (must stay untouched!)
        write_file(donor.join("already_private"), &[b'p'; 32]);
        write_file(target.join("already_private"), &[b'p'; 32]);
        set_mtime(&donor.join("already_private"));
        set_mtime(&target.join("already_private"));
        let priv_ino = fs::symlink_metadata(target.join("already_private"))
            .unwrap()
            .ino();

        let policy = MirrorEffectPolicy::default()
            .with_replace_mode(replace_mode)
            .with_sharing_policy(SharingPolicy::EnsurePrivateInode);
        let opts = ScopeOptions {
            copy_policy: CopyPolicy::Copy,
            ..ScopeOptions::default()
        };

        // Pass 1: privatizes ext_linked and same_inode with CopyPolicy::Copy and ZERO FIEMAP probes!
        let rep1 = SyncStream::bind(
            MtimeOnlyObs,
            policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts.clone())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(rep1.lanes[0].outcome, LaneOutcome::Completed, "{label}");
        assert_eq!(
            rep1.sharing_donor_cache_stats(),
            DonorSharingCacheStats::default(),
            "{label}: EnsurePrivateInode must issue ZERO FIEMAP probes"
        );
        let sh1 = rep1.lanes[0]
            .accounting
            .sharing()
            .expect("privacy accounting");
        assert_eq!(sh1.observation_probes, 0, "{label}");
        assert_eq!(sh1.repair_verification_probes, 0, "{label}");
        assert_eq!(sh1.sharing_repairs_verified, 0, "{label}");
        assert_eq!(sh1.sharing_verification_unmet, 0, "{label}");
        assert_eq!(sh1.observed_linked_target_files, 1, "{label}");
        assert_eq!(sh1.observed_same_inode_files, 1, "{label}");
        assert_eq!(sh1.privacy_renewals_attempted, 2, "{label}");
        assert_eq!(sh1.privacy_renewals_installed, 2, "{label}");
        assert_eq!(rep1.lanes[0].accounting.progress.files_copied, 2, "{label}");

        // Verify on-disk privatization and outside alias preservation!
        let ext_meta = fs::symlink_metadata(target.join("ext_linked")).unwrap();
        assert_eq!(ext_meta.len(), 64, "{label}");
        assert_eq!(ext_meta.nlink(), 1, "{label}");
        assert_ne!(ext_meta.ino(), outside_ino, "{label}");
        assert_eq!(
            fs::read(target.join("ext_linked")).unwrap(),
            vec![b'd'; 64],
            "{label}"
        );
        assert_eq!(
            fs::symlink_metadata(&outside).unwrap().nlink(),
            1,
            "{label}"
        );
        assert_eq!(fs::read(&outside).unwrap(), vec![b'r'; 63], "{label}");

        let same_meta = fs::symlink_metadata(target.join("same_inode")).unwrap();
        assert_eq!(same_meta.nlink(), 1, "{label}");
        assert_ne!(same_meta.ino(), donor_same_ino, "{label}");
        assert_eq!(
            fs::symlink_metadata(donor.join("same_inode"))
                .unwrap()
                .nlink(),
            1,
            "{label}"
        );

        assert_eq!(
            fs::symlink_metadata(target.join("already_private"))
                .unwrap()
                .ino(),
            priv_ino,
            "{label}: already-private file must remain untouched"
        );

        // Pass 2 (repeat run): ZERO writes, ZERO allocations (`sharing() == None`), ZERO FIEMAPs!
        let rep2 = SyncStream::bind(
            MtimeOnlyObs,
            policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(
            rep2.lanes[0].outcome,
            LaneOutcome::Completed,
            "{label} pass 2"
        );
        assert_eq!(
            rep2.lanes[0].accounting.progress.files_copied, 0,
            "{label} pass 2"
        );
        assert_eq!(
            rep2.lanes[0].accounting.progress.files_reflinked, 0,
            "{label} pass 2"
        );
        assert_eq!(rep2.lanes[0].accounting.renewed_owned, 0, "{label} pass 2");
        assert_eq!(
            rep2.lanes[0].accounting.sharing(),
            None,
            "{label} pass 2: settled private files allocate no accounting"
        );
        assert_eq!(
            rep2.sharing_donor_cache_stats(),
            DonorSharingCacheStats::default(),
            "{label} pass 2"
        );
    }
}

/// Regression (`recheck2`): calling `select_equal_file_sharing(0, EnsurePrivateInode, ...)` on a
/// linked target claims slot 0 immediately; a second call (`Disabled`, `EnsurePrivateInode`, `keep`,
/// or `renew_owned`) MUST fail immediately with `InvalidChoice` before mutating accounting or disk,
/// even without the `file-comparison` backend.
#[cfg(unix)]
#[test]
fn recheck2_ensure_private_inode_repeated_selection_rejected_without_cancelling_privacy() {
    use diff_dirs_transfer_sync::SharingPolicy;
    use std::os::unix::fs::MetadataExt;
    use std::time::{Duration, SystemTime};

    #[derive(Clone, Copy)]
    enum Second {
        Disabled,
        EnsurePrivateInode,
        Keep,
        RenewOwned,
    }

    struct BadSelector(Second);
    impl EffectPolicy<()> for BadSelector {
        fn select(&self, builder: &mut SelectionBuilder<'_, ()>) -> Result<(), EffectError> {
            for idx in 0..builder.len() {
                let d = builder.select_equal_file_sharing(
                    idx,
                    SharingPolicy::EnsurePrivateInode,
                    ReplaceMode::DirectReplace,
                )?;
                assert!(
                    d.renew_reason().is_some(),
                    "precondition: linked target must trigger privacy renewal"
                );
                match self.0 {
                    Second::Disabled => {
                        let _ = builder.select_equal_file_sharing(
                            idx,
                            SharingPolicy::Disabled,
                            ReplaceMode::DirectReplace,
                        )?;
                    }
                    Second::EnsurePrivateInode => {
                        let _ = builder.select_equal_file_sharing(
                            idx,
                            SharingPolicy::EnsurePrivateInode,
                            ReplaceMode::DirectReplace,
                        )?;
                    }
                    Second::Keep => builder.keep(idx)?,
                    Second::RenewOwned => {
                        builder.renew_owned(idx, ReplaceMode::DirectReplace, "manual")?
                    }
                }
            }
            Ok(())
        }
    }

    let mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
    let set_mtime = |p: &Path| {
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    };

    for (label, second) in [
        ("disabled", Second::Disabled),
        ("ensure_private_inode", Second::EnsurePrivateInode),
        ("keep", Second::Keep),
        ("renew_owned", Second::RenewOwned),
    ] {
        let s = Scratch::new(&format!("recheck2-privacy-redecide-{label}"));
        let donor = s.path("donor");
        let target = s.path("target");
        let outside = s.path("outside.bin");
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();
        write_file(donor.join("linked.bin"), b"payload-bytes");
        write_file(target.join("linked.bin"), b"payload-bytes");
        set_mtime(&donor.join("linked.bin"));
        set_mtime(&target.join("linked.bin"));
        fs::hard_link(target.join("linked.bin"), &outside).unwrap();
        let old_ino = fs::symlink_metadata(target.join("linked.bin"))
            .unwrap()
            .ino();

        // Preview fails loudly with InvalidChoice.
        let mut walker = Walker::bind_roots(
            ObserveAll::paired_only(),
            &donor,
            vec![LaneSpec::new(&target)],
        )
        .unwrap();
        while let Some(step) = walker.next_step().unwrap() {
            if let Step::Group(mut visit) = step {
                if visit.relative().as_os_str().is_empty() {
                    let lane = visit.lane_mut(0).unwrap();
                    let err = SelectionBuilder::preview(lane, &BadSelector(second)).unwrap_err();
                    assert_eq!(err.kind, EffectErrorKind::InvalidChoice, "{label}");
                    assert_eq!(err.stage, "select", "{label}");
                }
                visit.commit_default();
            }
        }

        // Live sync fails loudly pre-mutation with InvalidChoice and leaves target untouched.
        let rep = SyncStream::bind(
            ObserveAll::paired_only(),
            BadSelector(second),
            &donor,
            vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        assert!(
            matches!(rep.lanes[0].outcome, LaneOutcome::Failed { .. }),
            "{label}"
        );
        let err = rep.lanes[0]
            .primary_effect_error
            .as_ref()
            .expect("invalid choice");
        assert_eq!(err.kind, EffectErrorKind::InvalidChoice, "{label}");
        assert_eq!(err.stage, "select", "{label}");
        assert_eq!(
            err.disposition,
            FailureDisposition::PreRetirement,
            "{label}"
        );
        assert_eq!(
            fs::symlink_metadata(target.join("linked.bin"))
                .unwrap()
                .ino(),
            old_ino,
            "{label}"
        );
        assert_eq!(
            fs::symlink_metadata(target.join("linked.bin"))
                .unwrap()
                .nlink(),
            2,
            "{label}"
        );
        assert_eq!(rep.lanes[0].accounting.progress.files_copied, 0, "{label}");
    }
}

/// `adr-continuation0` §1 witness: donor directory named `.diff-dirs-stage-<pid>-0` (mode 0700)
/// plus a sibling file `.diff-dirs-stage-<pid>-<next>` under both `0700` Tier 1 sibling stage
/// and `0755` Tier 2 wrapper, paused after root visit and resumed through JSON:
/// - `reserved_stage_names` is persisted ONCE on the parent frame lane (not duplicated on pending children).
/// - Resuming never allocates the entry's own final basename or any observed sibling stage name.
/// - Final name stays absent until publication and publishes cleanly with zero `EEXIST`.
#[cfg(all(unix, feature = "experimental-continuation"))]
#[test]
fn adr_continuation0_private_stage_name_collision_and_reserved_names_survive_pause() {
    let s = Scratch::new("adr-cont-stage-collision");
    let pid = std::process::id();

    for (tag, parent_mode) in [("tier1_0700", 0o700), ("tier2_0755", 0o755)] {
        let donor = s.path(&format!("donor_{tag}"));
        let target = s.path(&format!("target_{tag}"));
        fs::create_dir(&donor).unwrap();
        fs::create_dir(&target).unwrap();
        set_mode(&target, parent_mode);

        // Exact adr-continuation0 witness name `.diff-dirs-stage-<pid>-0` (mode 0700) with child `x`,
        // PLUS a sibling file `.diff-dirs-stage-<pid>-9999` to verify non-pending siblings are also
        // retained once per parent/lane across pause/resume without relisting.
        let stage_dir_name = format!(".diff-dirs-stage-{pid}-0");
        let sibling_file_name = format!(".diff-dirs-stage-{pid}-9999");
        write_file(donor.join(&stage_dir_name).join("x"), b"payload-x");
        set_mode(donor.join(&stage_dir_name), 0o700);
        write_file(donor.join(&sibling_file_name), b"non-pending-sibling");

        let mut q = QuiescentSync::bind(
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            &donor,
            vec![StreamLaneSpec::writer(
                &target,
                ScopeOptions {
                    publication: PublicationPolicy::RequirePrivate,
                    ..ScopeOptions::default()
                },
            )],
            SyncStreamConfig::default(),
        )
        .unwrap();

        // Step 1: visit root, queuing pending CreateDir for `.diff-dirs-stage-<pid>-0` and writing sibling file.
        assert!(q.step_once().unwrap());
        let PauseStatus::Paused(parts) = q.pause().unwrap() else {
            panic!("{tag}: root boundary must be quiescent");
        };

        // Reserved stage names MUST be saved ONCE on the parent frame lane and include BOTH
        // the pending directory name and the observed non-pending sibling name.
        assert_eq!(parts.frames.len(), 1, "{tag}");
        let reserved = &parts.frames[0].lanes[0].reserved_stage_names;
        assert!(
            reserved
                .iter()
                .any(|n| n == &std::ffi::OsString::from(&stage_dir_name)),
            "{tag}: reserved_stage_names must retain pending dir name, got {reserved:?}"
        );
        assert!(
            reserved
                .iter()
                .any(|n| n == &std::ffi::OsString::from(&sibling_file_name)),
            "{tag}: reserved_stage_names must retain observed non-pending sibling name, got {reserved:?}"
        );
        for pending in &parts.frames[0].pending_children {
            assert!(
                pending
                    .lanes
                    .iter()
                    .all(|l| l.reserved_stage_names.is_empty()),
                "{tag}: reserved_stage_names must NOT be duplicated onto pending children"
            );
        }

        // Round-trip through JSON and resume.
        let json = serde_json::to_string(&parts).unwrap();
        let restored: PartsV7<()> = serde_json::from_str(&json).unwrap();
        assert_eq!(
            restored, parts,
            "{tag}: PartsV7 with reserved_stage_names must round-trip losslessly"
        );

        let mut resumed = QuiescentSync::resume(
            restored,
            ObserveAll::including_one_sided(),
            MirrorEffectPolicy::default(),
            WalkerConfig::default(),
        )
        .unwrap();

        // Step into `.diff-dirs-stage-<pid>-0` (materializing its private stage & copying `x`, BEFORE Finish).
        assert!(resumed.step_once().unwrap());
        assert!(
            resumed.is_pinned(),
            "{tag}: active private stage must be pinned before Finish"
        );
        assert!(
            !target.join(&stage_dir_name).exists(),
            "{tag}: final directory/wrapper MUST stay hidden at final name before publication!"
        );

        let report = resumed.run_to_completion().unwrap();
        assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed, "{tag}");
        assert!(report.lanes[0].accounting.policy.satisfied, "{tag}");
        assert_eq!(report.lanes[0].accounting.published_roots, 1, "{tag}");
        assert_eq!(
            report.lanes[0].accounting.visible_completed, 3,
            "{tag}: sibling file + dir + x"
        );
        assert_eq!(
            fs::read(target.join(&stage_dir_name).join("x")).unwrap(),
            b"payload-x",
            "{tag}"
        );
        assert_eq!(
            fs::read(target.join(&sibling_file_name)).unwrap(),
            b"non-pending-sibling",
            "{tag}"
        );
        // Verify no leftover stage directories other than our legitimate data entries.
        let names: Vec<std::ffi::OsString> = fs::read_dir(&target)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            names.len(),
            2,
            "{tag}: only the two data entries may remain, got {names:?}"
        );
    }
}

/// `adr-continuation0` §2 witness (library API):
/// - `SyncStream::bind` / `QuiescentSync::bind` absolutizes relative roots lexically against
///   `current_dir()` without `fs::canonicalize`, keeping no-follow symlink rejection intact.
/// - `PartsV7::validate()` and `QuiescentSync::resume()` reject relative `source_root` or
///   relative `target_root` with `CheckpointError::InvalidState` BEFORE touching disk.
#[cfg(all(unix, feature = "experimental-continuation"))]
#[test]
fn adr_continuation0_relative_roots_bound_absolute_and_relative_checkpoint_rejected() {
    use std::os::unix::fs::symlink;

    let s = Scratch::new("adr-cont-rel-roots");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("docs/a.txt"), b"from-donor");
    write_file(target.join("docs/local.txt"), b"keep-until-valid-resume");

    // Compute relative paths from current_dir() to our scratch donor & target without mutating process cwd.
    let cwd = std::env::current_dir().unwrap();
    let rel_from_cwd = |abs: &Path| -> PathBuf {
        let mut up = PathBuf::new();
        for _ in cwd.components() {
            up.push("..");
        }
        // Strip leading RootDir component from `abs` so `up.join(tail)` is strictly relative!
        let mut comps = abs.components();
        assert!(matches!(comps.next(), Some(std::path::Component::RootDir)));
        up.join(comps.as_path())
    };
    let rel_donor = rel_from_cwd(&donor);
    let rel_target = rel_from_cwd(&target);
    assert!(!rel_donor.is_absolute());
    assert!(!rel_target.is_absolute());

    // 1. Relative symlink target root must STILL be rejected under no-follow (`follow_root_symlinks == false`).
    let link_target = s.path("link_target");
    symlink(&target, &link_target).unwrap();
    let rel_link_target = rel_from_cwd(&link_target);
    assert!(!rel_link_target.is_absolute());
    let symlink_err = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &rel_donor,
        vec![StreamLaneSpec::writer(
            &rel_link_target,
            ScopeOptions::default(),
        )],
        SyncStreamConfig::default(),
    );
    assert!(
        symlink_err.is_err(),
        "relative symlink root must remain rejected under no-follow"
    );

    // 2. Valid relative roots are bound lexically as absolute paths at `bind` time.
    let mut q = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &rel_donor,
        vec![StreamLaneSpec::writer(&rel_target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();
    assert!(q.step_once().unwrap());
    let PauseStatus::Paused(parts) = q.pause().unwrap() else {
        panic!("expected quiescent pause after root");
    };
    assert!(
        parts.source_root.is_absolute(),
        "saved source_root must be absolute: {:?}",
        parts.source_root
    );
    assert!(
        parts.lanes[0].target_root.is_absolute(),
        "saved target_root must be absolute: {:?}",
        parts.lanes[0].target_root
    );

    // 3. Hand-crafted PartsV7 with relative `source_root` or relative `target_root` MUST be
    //    rejected cleanly by `validate()` and `resume()` BEFORE touching disk.
    let mut bad_src = parts.clone();
    bad_src.source_root = PathBuf::from("s");
    assert!(matches!(
        bad_src.validate(),
        Err(CheckpointError::InvalidState(_))
    ));
    let err_src = QuiescentSync::resume(
        bad_src,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .err()
    .expect("relative source_root must fail resume");
    assert!(
        matches!(err_src, CheckpointError::InvalidState(_)),
        "got {err_src:?}"
    );

    let mut bad_tgt = parts.clone();
    bad_tgt.lanes[0].target_root = PathBuf::from("t");
    assert!(matches!(
        bad_tgt.validate(),
        Err(CheckpointError::InvalidState(_))
    ));
    let err_tgt = QuiescentSync::resume(
        bad_tgt,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .err()
    .expect("relative target_root must fail resume");
    assert!(
        matches!(err_tgt, CheckpointError::InvalidState(_)),
        "got {err_tgt:?}"
    );

    // Rejected resumes MUST NOT touch disk!
    assert_eq!(
        fs::read(target.join("docs/local.txt")).unwrap(),
        b"keep-until-valid-resume"
    );
    assert!(!target.join("docs/a.txt").exists());
}

/// `adr-continuation0` §3 witness: nested wrapper cleanup failure (`PublishedCleanupFailed`)
/// survives TWO JSON round-trips through `PartsV7` with ZERO degradation:
/// - `primary_effect_error` stays `Some(PublishedCleanupFailed)` with `remove_private_wrapper`
/// - `LaneOutcome::Failed.primary.stage` stays `"remove_private_wrapper"` (NEVER `"resumed_failure"`)
/// - `primary.message` stays identical across original, round-trip 1, and round-trip 2 (no repeated prefix)
/// - `cleanups.len()` stays `1` across all three reports
#[cfg(all(unix, feature = "experimental-continuation"))]
#[test]
fn adr_continuation0_nested_published_cleanup_failure_survives_double_json_round_trip() {
    let s = Scratch::new("adr-cont-double-resume-failure");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("sub/x.txt"), b"nested-body");
    fs::create_dir(&target).unwrap();
    set_mode(&target, 0o755);

    let faults = StreamFaults::new();
    faults.inject_wrapper_cleanup_error("sub", "injected nested wrapper rmdir failure");

    let mut q = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target,
            ScopeOptions {
                publication: PublicationPolicy::RequirePrivate,
                faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Drive through root group, `sub` group, and `sub` finish (publishes `sub`, fails wrapper cleanup).
    assert!(q.step_once().unwrap()); // root group
    assert!(q.step_once().unwrap()); // sub group
    assert!(q.step_once().unwrap()); // sub finish -> wrapper cleanup failure; root still pinned for unwind
    assert!(
        q.is_pinned(),
        "open parent frame must stay pinned until Step::Cleanup unwinds"
    );

    // Drain through root Step::Cleanup unwind to quiescence and capture PartsV7.
    let parts1 = q.drain_and_pause().unwrap();
    let report0 = q.into_report();

    // JSON round-trip #1 -> resume -> pause again!
    let json1 = serde_json::to_string(&parts1).unwrap();
    let decoded1: PartsV7<()> = serde_json::from_str(&json1).unwrap();
    let mut q1 = QuiescentSync::resume(
        decoded1,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap();
    let parts2 = q1.drain_and_pause().unwrap();
    let report1 = q1.into_report();

    // JSON round-trip #2 -> resume -> run to completion!
    let json2 = serde_json::to_string(&parts2).unwrap();
    let decoded2: PartsV7<()> = serde_json::from_str(&json2).unwrap();
    let report2 = QuiescentSync::resume(
        decoded2,
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    let (orig_stage, orig_lane_msg) = match &report0.lanes[0].outcome {
        LaneOutcome::Failed { primary, .. } => (primary.stage, primary.message.clone()),
        other => panic!("expected Failed outcome, got {other:?}"),
    };
    let orig_eff_msg = report0.lanes[0]
        .primary_effect_error
        .as_ref()
        .expect("original primary_effect_error")
        .message
        .clone();
    assert_eq!(orig_stage, "remove_private_wrapper");

    for (label, rep) in [
        ("original", &report0),
        ("round_trip_1", &report1),
        ("round_trip_2", &report2),
    ] {
        let lane = &rep.lanes[0];
        assert!(!lane.accounting.policy.satisfied, "{label}");
        assert_eq!(lane.accounting.published_roots, 1, "{label}");
        assert_eq!(lane.accounting.visible_completed, 2, "{label}");
        assert_eq!(
            lane.cleanups.len(),
            1,
            "{label}: cleanup events must survive pause/resume"
        );
        assert_eq!(lane.cleanups[0].relative, Path::new(""), "{label}");
        match &lane.outcome {
            LaneOutcome::Failed {
                primary,
                secondary_cleanup,
                visible_completed,
            } => {
                assert_eq!(
                    primary.stage, "remove_private_wrapper",
                    "{label}: stage must NOT degrade to resumed_failure"
                );
                assert_eq!(primary.relative, Path::new("sub"), "{label}");
                assert_eq!(
                    primary.message, orig_lane_msg,
                    "{label}: message must NOT accumulate repeated stage prefixes"
                );
                assert!(secondary_cleanup.is_empty(), "{label}");
                assert_eq!(*visible_completed, 2, "{label}");
            }
            other => panic!("{label}: expected Failed outcome, got {other:?}"),
        }
        let eff = lane
            .primary_effect_error
            .as_ref()
            .unwrap_or_else(|| panic!("{label}: primary_effect_error must survive pause/resume"));
        assert_eq!(
            eff.disposition,
            FailureDisposition::PublishedCleanupFailed,
            "{label}"
        );
        assert_eq!(eff.stage, "remove_private_wrapper", "{label}");
        assert_eq!(eff.side, FailureSide::Target, "{label}");
        assert_eq!(eff.kind, EffectErrorKind::InjectedFault, "{label}");
        assert_eq!(eff.relative, Path::new("sub"), "{label}");
        assert_eq!(eff.message, orig_eff_msg, "{label}");
        assert!(lane.secondary_cleanup_errors.is_empty(), "{label}");

        let receipt = lane
            .project_failure_receipt(&donor)
            .unwrap_or_else(|| panic!("{label}: failure receipt must project"));
        assert_eq!(receipt.primary.stage, "remove_private_wrapper", "{label}");
        assert_eq!(
            receipt.primary.disposition,
            Some(FailureDisposition::PublishedCleanupFailed),
            "{label}"
        );
        assert_eq!(receipt.primary.side, Some(FailureSide::Target), "{label}");
    }
    assert_eq!(fs::read(target.join("sub/x.txt")).unwrap(), b"nested-body");
    assert_no_stage_artifacts(&target);
}
