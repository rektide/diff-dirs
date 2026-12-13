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

use diff_dirs_transfer_sync::stream::policy::{enrich_leaf_payload, mode_bits};
use diff_dirs_transfer_sync::{
    CheckpointError, CopyPolicy, CreateMode, EffectAction, EffectError, EffectPolicy, FailPolicy, MirrorEffectPolicy, PARTS_V6_VERSION, PartsV6,
    PauseStatus, PreparedEntry, PreparedGroup, QuiescentSync, ReplaceMode, ScopeOptions, StreamFaults, StreamLaneSpec, SyncStream, SyncStreamConfig,
};
use diff_dirs_tree_compare::{LaneOutcome, WalkerConfig};
use diff_dirs_tree_inspect::observation::{
    Available, EarlyHints, EnrichableLane, EntryView, NameAdmission, ObservationPolicy, ObserveAll, PolicyError, RootAdmission, RootBinding, ShapeDecision,
    ShapeInput, SidePresence, Sides, SourceObservation,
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
        SyncStreamConfig::default(),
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
    assert_eq!(lane_a_obs.target_listings, 0, "lane A must perform 0 target readdir");
    assert_eq!(lane_a_obs.target_metadata_acquisitions, 0, "lane A must perform 0 target lstat");
    assert_eq!(lane_a_obs.comparisons_evaluated, 0, "lane A must perform 0 leaf comparisons");

    // Verify lane A created exact tree (`a (0640)`, `empty/ (0710)`, `link -> a`, `sub/nested.txt`) with 0 staging slots!
    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target_a.join("a")).unwrap(), b"hello-a");
    assert_eq!(get_mode(target_a.join("a")), 0o640);
    assert!(target_a.join("empty").is_dir());
    assert_eq!(get_mode(target_a.join("empty")), 0o710);
    assert_eq!(fs::read_link(target_a.join("link")).unwrap(), Path::new("a"));
    assert_eq!(fs::read(target_a.join("sub/nested.txt")).unwrap(), b"nested");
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

        let stream = SyncStream::bind(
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
            },
        )
        .unwrap();

        let report = stream.run_to_completion().unwrap();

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
            report.lanes[0].cleanups.last().is_some_and(|c| c.relative == Path::new("")),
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
                assert!(primary.message.contains("injected late write failure"), "primary: {primary}");
                assert_eq!(secondary_cleanup.len(), 1, "must preserve secondary cleanup error");
                assert!(secondary_cleanup[0].message.contains("injected secondary cleanup error"));
                // Visible completed includes `new/`, `z_pending/`, `new/0_ro/`, `new/a`!
                assert!(*visible_completed >= 2, "expected honest visible_completed > 0, got {visible_completed}");
            }
            other => panic!("expected lane A Failed, got {other:?}"),
        }

        // Lane B behavior depends cleanly on `FailPolicy`!
        match fail_policy {
            FailPolicy::ContinueOtherLanes => {
                assert_eq!(report.lanes[1].outcome, LaneOutcome::Completed);
                assert_eq!(fs::read(target_b.join("new/b_boom")).unwrap(), b"triggers-failure");
                assert_eq!(fs::read(target_b.join("z_pending/file")).unwrap(), b"never-entered");
            }
            FailPolicy::SoftFailFast => {
                assert!(
                    matches!(report.lanes[1].outcome, LaneOutcome::Failed { .. }),
                    "SoftFailFast must abort peer lane B cleanly, got {:?}",
                    report.lanes[1].outcome
                );
                assert!(!report.lanes[1].cleanups.is_empty(), "lane B must unwind via Cleanup");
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

        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<JwRegion>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: JwRegion::Search,
                sides: Sides::BOTH,
            })
        }

        fn names(&self, ctx: &JwRegion, parent: &Path, name: &OsStr, _presence: SidePresence, _early: EarlyHints) -> NameAdmission {
            // Prune VCS & tracked source subtrees BEFORE any lstat!
            if name == ".jj" || name == ".git" || (parent.as_os_str().is_empty() && name == "src") {
                return NameAdmission::Prune;
            }
            if *ctx == JwRegion::Search && name == "README.md" {
                return NameAdmission::Prune;
            }
            NameAdmission::Observe
        }

        fn shape(&self, ctx: &JwRegion, input: ShapeInput<'_>) -> Result<ShapeDecision<JwRegion>, PolicyError> {
            let src_dir = matches!(input.source_kind, SourceObservation::Observed(Available::Present(Kind::Directory)));
            let tgt_dir = input.target_kind == Available::Present(Kind::Directory);
            let src_present = matches!(input.source_kind, SourceObservation::Observed(Available::Present(_)));
            let tgt_present = matches!(input.target_kind, Available::Present(_));

            let demands = SideDemands {
                source: Demand {
                    attributes: src_present,
                    literal_link: false,
                },
                target: Demand {
                    attributes: tgt_present,
                    literal_link: false,
                },
            };

            let mut decision = ShapeDecision::compare(ComparisonRecipe::stat_key(), demands);
            if src_dir {
                let next_ctx = if input.name == "node_modules" || input.name == "cache" || *ctx == JwRegion::SelectedMirror {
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
        fn prepare(&self, lane: &mut EnrichableLane<'_, JwRegion>) -> Result<PreparedGroup<JwRegion>, EffectError> {
            let lane_id = lane.lane();
            let relative = lane.relative().to_path_buf();
            let ctx = *lane.context();
            let mut entries = Vec::with_capacity(lane.len());

            for idx in 0..lane.len() {
                let summary = lane.entry_summary(idx);
                if summary.omitted {
                    continue;
                }
                let (name, rel) = {
                    let v = lane.entry(idx);
                    (v.name.to_os_string(), v.rel.to_path_buf())
                };
                let child_ctx = lane.default_descent(idx).map(|d| d.context).unwrap_or(ctx);

                let action = match (ctx, summary.source_kind, summary.target_kind) {
                    (JwRegion::Search, SourceObservation::Observed(Available::Present(Kind::Directory)), Available::Absent)
                        if child_ctx == JwRegion::Search =>
                    {
                        let meta = lane.enrich_donor_attributes(idx).unwrap();
                        let desired_mode = meta.as_deref().map_or(0o755, |m| mode_bits(m, 0o755));
                        EffectAction::CreateIfNeeded {
                            desired_mode,
                            sides: Sides::SOURCE_ONLY,
                            child_context: child_ctx,
                        }
                    }
                    (_, SourceObservation::Observed(Available::Present(Kind::Directory)), Available::Absent) => {
                        let meta = lane.enrich_donor_attributes(idx).unwrap();
                        let desired_mode = meta.as_deref().map_or(0o755, |m| mode_bits(m, 0o755));
                        EffectAction::CreateDir {
                            mode: CreateMode::VisibleDirect,
                            desired_mode,
                            sides: Sides::SOURCE_ONLY,
                            child_context: child_ctx,
                        }
                    }
                    (_, SourceObservation::Observed(Available::Present(Kind::Directory)), Available::Present(Kind::Directory)) => EffectAction::KeepDir {
                        sides: Sides::BOTH,
                        child_context: child_ctx,
                        desired_mode: None,
                    },
                    (JwRegion::SelectedMirror, SourceObservation::Observed(Available::Present(Kind::File)), Available::Absent) => {
                        let payload = enrich_leaf_payload(lane, idx, Kind::File)?;
                        EffectAction::CreateLeaf { payload }
                    }
                    (JwRegion::SelectedMirror, SourceObservation::Observed(Available::Present(Kind::File)), Available::Present(Kind::File)) => {
                        if summary.comparison == Comparison::Equal {
                            // Explicitly verify neutral `Comparison::Equal` is NOT falsified,
                            // yet lowered to `RenewOwned`!
                            if rel == Path::new("cache/unchanged.bin") {
                                self.observed_equal_on_cache.fetch_add(1, Ordering::Relaxed);
                            }
                            let payload = enrich_leaf_payload(lane, idx, Kind::File)?;
                            EffectAction::RenewOwned {
                                mode: ReplaceMode::DirectReplace,
                                payload,
                                old_kind: Kind::File,
                                reason: "extent_not_shared",
                            }
                        } else {
                            let payload = enrich_leaf_payload(lane, idx, Kind::File)?;
                            EffectAction::ReplaceLeaf {
                                mode: ReplaceMode::DirectReplace,
                                payload,
                                old_kind: Kind::File,
                            }
                        }
                    }
                    _ => EffectAction::Keep,
                };

                entries.push(PreparedEntry {
                    index: idx,
                    name,
                    rel,
                    comparison: summary.comparison,
                    action,
                });
            }

            Ok(PreparedGroup {
                lane: lane_id,
                relative,
                entries,
            })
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
    write_file(donor.join("packages/app/node_modules/pkg/ro/index.js"), b"module.exports = 1;");
    set_mode(donor.join("packages/app/node_modules/pkg/ro"), 0o550);

    // Paired `cache/unchanged.bin` with identical bytes AND identical mtime (`Comparison::Equal`!)
    write_file(donor.join("cache/unchanged.bin"), b"identical-cached-bytes");
    write_file(target.join("cache/unchanged.bin"), b"identical-cached-bytes");
    let donor_mtime = fs::metadata(donor.join("cache/unchanged.bin")).unwrap().modified().unwrap();
    fs::File::options()
        .write(true)
        .open(target.join("cache/unchanged.bin"))
        .unwrap()
        .set_modified(donor_mtime)
        .unwrap();
    let old_cache_ino = fs::metadata(target.join("cache/unchanged.bin")).unwrap().ino();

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
    assert_eq!(equal_hits.load(Ordering::Relaxed), 1, "cache/unchanged.bin must stay Comparison::Equal");
    assert_eq!(report.lanes[0].accounting.renewed_owned, 1);
    let new_cache_ino = fs::metadata(target.join("cache/unchanged.bin")).unwrap().ino();
    assert_ne!(old_cache_ino, new_cache_ino, "RenewOwned must install a fresh inode");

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
            assert_eq!(*visible_completed, 0, "unpublished ExpandStage must report 0 visible_completed");
        }
        other => panic!("expected Failed on mid-expand error, got {other:?}"),
    }
    // Old target file `foo` MUST still be intact and ALL stage dirs cleaned up (even with `0550` interior)!
    assert!(target.join("foo").is_file());
    assert_eq!(fs::read(target.join("foo")).unwrap(), b"original-target-leaf");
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
    assert_eq!(fs::read(target.join("foo/0_ro/inner")).unwrap(), b"inside-0550");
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
        fn prepare(&self, lane: &mut EnrichableLane<'_, ()>) -> Result<PreparedGroup<()>, EffectError> {
            self.inner.prepare(lane)
        }

        fn check_collapse_descendant(&self, _ctx: &(), entry: EntryView<'_>) -> Result<(), EffectError> {
            if self.protect_keep && entry.name == "keep" {
                return Err(EffectError::new("preserve_keep", entry.rel, "descendant bar/keep is protected"));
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

    assert!(matches!(refused.lanes[0].outcome, LaneOutcome::Failed { .. }));
    assert!(target.join("bar").is_dir());
    assert_eq!(get_mode(target.join("bar")), 0o555, "preflight must not chmod target dir");
    assert_eq!(fs::read(target.join("bar/drop")).unwrap(), b"would-be-deleted", "bar/drop must survive untouched");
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
    write_file(target_atomic_fail.join("data.bin"), b"must-survive-clone-failure");

    // 1. DirectReplace: succeeds with ZERO staging slots!
    let direct = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::DirectReplace),
        &donor,
        vec![StreamLaneSpec::writer(&target_direct, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(direct.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target_direct.join("data.bin")).unwrap(), b"new-updated-payload");
    assert_eq!(direct.lanes[0].accounting.staging_slots_created, 0, "DirectReplace must create 0 staging slots");
    assert_no_stage_artifacts(&target_direct);

    // 2. AtomicStagedReplace (success): succeeds via sibling stage slot + rename.
    let atomic_ok = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default().with_replace_mode(ReplaceMode::AtomicStagedReplace),
        &donor,
        vec![StreamLaneSpec::writer(&target_atomic, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    assert_eq!(atomic_ok.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target_atomic.join("data.bin")).unwrap(), b"new-updated-payload");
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
    assert!(matches!(atomic_fail.lanes[0].outcome, LaneOutcome::Failed { .. }));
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
        vec![StreamLaneSpec::writer(&target_uninterrupted, ScopeOptions::default())],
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
        vec![StreamLaneSpec::writer(&target_resumed, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap();

    // Step 1: Root `""` GroupVisit commits paired children `[a_paired, b_paired, c_paired]`.
    // Every open frame & pending child is paired `Visible` -> quiescent!
    assert!(qsync.step_once().unwrap());
    assert!(!qsync.is_pinned(), "paired children must be quiescent");
    let parts_after_root = match qsync.pause() {
        PauseStatus::Paused(p) => p,
        PauseStatus::BusyPinnedRegion => panic!("expected quiescent pause after root"),
    };
    assert_eq!(parts_after_root.version, PARTS_V6_VERSION);
    assert_eq!(PARTS_V6_VERSION, 6);

    // Reject unsupported legacy versions (v3 and v5) cleanly — ZERO migration code!
    for bad_ver in [3u32, 5u32, 7u32] {
        let mut bad = parts_after_root.clone();
        bad.version = bad_ver;
        let err = QuiescentSync::resume(bad, ObserveAll::including_one_sided(), MirrorEffectPolicy::default(), WalkerConfig::default())
            .err()
            .expect("must reject non-v6 version");
        assert!(
            matches!(err, CheckpointError::UnsupportedVersion { found, expected: 6 } if found == bad_ver),
            "expected UnsupportedVersion({bad_ver}), got {err:?}"
        );
    }

    // Round-trip `PartsV6` through JSON and resume in a brand-new `Walker`!
    let json = serde_json::to_string(&parts_after_root).unwrap();
    let decoded: PartsV6<()> = serde_json::from_str(&json).unwrap();
    let mut qsync = QuiescentSync::resume(decoded, ObserveAll::including_one_sided(), MirrorEffectPolicy::default(), WalkerConfig::default()).unwrap();

    // Advance until we enter `b_paired/` and open the `ExpandStage` for `b_paired/exp` (a pinned region!).
    while !qsync.is_pinned() {
        assert!(qsync.step_once().unwrap(), "must reach pinned ExpandStage inside b_paired");
    }

    // Hard `pause()` inside pinned region MUST return `BusyPinnedRegion` with ZERO extra writes!
    assert!(!target_resumed.join("b_paired/exp").is_dir(), "ExpandStage not yet published");
    assert_eq!(qsync.pause(), PauseStatus::BusyPinnedRegion);
    assert!(!target_resumed.join("b_paired/exp").is_dir(), "hard pause must do 0 extra writes");
    assert!(!target_resumed.join("c_paired/two.txt").exists(), "c_paired not yet entered");

    // `drain_and_pause()` settles the pinned `ExpandStage` through its closing `Step::Finish`,
    // publishing `b_paired/exp`, and pauses BEFORE `c_paired`!
    let drained_parts = qsync.drain_and_pause().unwrap();
    assert_eq!(drained_parts.version, 6);
    assert!(target_resumed.join("b_paired/exp").is_dir(), "drain_and_pause must settle ExpandStage");
    assert_eq!(fs::read(target_resumed.join("b_paired/exp/x.txt")).unwrap(), b"expanded-x");
    assert!(!target_resumed.join("c_paired/two.txt").exists(), "must stop at quiescent boundary before c_paired");

    // Serialize & resume again in a fresh `Walker` to finish `c_paired`!
    let json2 = serde_json::to_string(&drained_parts).unwrap();
    let decoded2: PartsV6<()> = serde_json::from_str(&json2).unwrap();
    let final_report = QuiescentSync::resume(decoded2, ObserveAll::including_one_sided(), MirrorEffectPolicy::default(), WalkerConfig::default())
        .unwrap()
        .run_to_completion()
        .unwrap();

    assert_eq!(final_report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target_resumed.join("root.txt")).unwrap(), b"root");
    assert_eq!(fs::read(target_resumed.join("a_paired/one.txt")).unwrap(), b"one");
    assert_eq!(fs::read(target_resumed.join("b_paired/exp/y.txt")).unwrap(), b"expanded-y");
    assert_eq!(fs::read(target_resumed.join("c_paired/two.txt")).unwrap(), b"two");
    assert_no_stage_artifacts(&target_resumed);

    // Completed Progress matches the uninterrupted reference run identically!
    assert_eq!(
        final_report.lanes[0].accounting.progress,
        reference.lanes[0].accounting.progress,
        "resumed run progress must match uninterrupted run identically"
    );
}

/// 8. Hard `pause()` returns `BusyPinnedRegion` inside BOTH `CreateDir` and `CreateIfNeeded`
///    pinned regions, and `drain_and_pause()` settles them cleanly before emitting `PartsV6`.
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

    // After root `GroupVisit`, `a_create` (`CreateDir` `VisibleDirect`) is opened in pending children -> pinned!
    assert!(qsync.step_once().unwrap());
    assert!(qsync.is_pinned(), "unfinalized CreateDir must be a pinned region");
    assert_eq!(qsync.pause(), PauseStatus::BusyPinnedRegion);
    assert!(!target.join("a_create/file.txt").exists(), "hard pause must do 0 extra writes");

    // `drain_and_pause()` settles `a_create` through its `Step::Finish`, leaving only paired `b_paired`!
    let drained = qsync.drain_and_pause().unwrap();
    assert_eq!(drained.version, 6);
    assert_eq!(fs::read(target.join("a_create/file.txt")).unwrap(), b"created-subtree");
    assert!(!target.join("b_paired/keep.txt").exists(), "must stop before paired b_paired");

    let resumed = QuiescentSync::resume(drained, ObserveAll::including_one_sided(), MirrorEffectPolicy::default(), WalkerConfig::default())
        .unwrap()
        .run_to_completion()
        .unwrap();
    assert_eq!(resumed.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(fs::read(target.join("b_paired/keep.txt")).unwrap(), b"paired-after-create");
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
        report.lanes[0].accounting.progress.directory_permissions_set, 1,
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

        fn names(&self, _ctx: &(), _parent: &Path, name: &OsStr, _presence: SidePresence, _early: EarlyHints) -> NameAdmission {
            if name == "keep" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }

        fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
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

    assert!(matches!(report.lanes[0].outcome, LaneOutcome::Failed { .. }));
    assert!(target.join("bar").is_dir());
    assert_eq!(fs::read(target.join("bar/drop")).unwrap(), b"drop");
    assert_eq!(fs::read(target.join("bar/keep")).unwrap(), b"keep");
}
