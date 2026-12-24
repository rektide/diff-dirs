//! Coordinated cold-path failure receipts and metadata accounting tests
//! covering every row of `design/performance-safety/adr-receipts0.gpt63a.md`.
#![cfg(unix)]

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Command;

use diff_dirs_transfer_sync::{
    CopyPolicy, Failure, FailureDisposition, FailureSide, Issue, MirrorEffectPolicy, Progress,
    PublicationPolicy, ScopeOptions, StreamFaults, StreamLaneSpec, SyncStream, SyncStreamConfig,
    XattrNamespace, XattrSyncPolicy, mirror, project_lane_failure, project_lane_failure_receipt,
};
#[cfg(feature = "experimental-continuation")]
use diff_dirs_transfer_sync::{EffectErrorKind, FailPolicy, PartsV7, PauseStatus, QuiescentSync};
#[cfg(target_os = "linux")]
use diff_dirs_transfer_sync::{ReplaceMode, SharingPolicy, UnknownSharingAction};
#[cfg(feature = "experimental-continuation")]
use diff_dirs_tree_compare::WalkerConfig;
use diff_dirs_tree_inspect::observation::ObserveAll;
use diff_dirs_tree_inspect::{XattrObservation, read_xattrs_nofollow};

struct Scratch {
    dir: tempfile::TempDir,
}

impl Scratch {
    fn new(tag: &str) -> Self {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.test-agent/coordinated-receipts");
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix(&format!("{tag}-"))
            .tempdir_in(&base)
            .unwrap();
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

fn write_file(path: impl AsRef<Path>, bytes: &[u8]) {
    let p = path.as_ref();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(p, bytes).unwrap();
}

fn set_mode(path: impl AsRef<Path>, mode: u32) {
    fs::set_permissions(path.as_ref(), fs::Permissions::from_mode(mode)).unwrap();
}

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

#[test]
fn generic_issue_without_provider_cause_never_fabricates_pre_retirement() {
    let issue = Issue {
        operation: "custom_check",
        path: PathBuf::from("/some/target/file"),
        cause: Box::new(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "generic io",
        )),
    };
    assert_eq!(
        issue.disposition(),
        None,
        "missing disposition evidence must return None, never PreRetirement"
    );
    assert_eq!(issue.side(), None);
    assert_eq!(issue.effect_kind(), None);
    assert_eq!(
        issue.io_error().map(io::Error::kind),
        Some(io::ErrorKind::PermissionDenied)
    );

    let failure = Failure {
        planned: 0,
        policy: Box::default(),
        primary: Box::new(issue),
        secondary: Box::default(),
        completed: Progress::default(),
        observed: None,
    };
    assert_eq!(failure.disposition(), None);
    assert_eq!(failure.side(), None);
    assert_eq!(failure.effect_kind(), None);
}

#[test]
fn unreadable_donor_projects_identically_across_stream_receipt_and_facade() {
    let s = Scratch::new("unreadable-donor");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("a"), b"donor-new-bytes-longer");
    write_file(target.join("a"), b"old-target-bytes");
    let orig_ino = fs::symlink_metadata(target.join("a")).unwrap().ino();
    set_mode(donor.join("a"), 0o000);

    // 1. Raw SyncStream + canonical provider projections
    let stream_report = SyncStream::bind(
        ObserveAll::default(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(&target, ScopeOptions::default())],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let lane = &stream_report.lanes[0];
    let projected =
        project_lane_failure(lane, &donor, &target).expect("failed lane projects Failure");
    let receipt =
        project_lane_failure_receipt(lane, &donor, &target).expect("failed lane projects Receipt");

    // 2. facade::mirror consuming the exact same provider conversion
    let facade_fail =
        mirror(&donor, &target, CopyPolicy::Copy).expect_err("unreadable donor must fail");
    set_mode(donor.join("a"), 0o644);

    // Both agree on donor side, donor path, PreRetirement, planned=1, completed=0, EACCES, and disk survival.
    for (label, fail) in [("stream", &projected), ("facade", &facade_fail)] {
        assert_eq!(fail.primary.operation, "open_donor", "{label}");
        assert_eq!(fail.primary.path, donor.join("a"), "{label}");
        assert_eq!(fail.side(), Some(FailureSide::Donor), "{label}");
        assert_eq!(
            fail.disposition(),
            Some(FailureDisposition::PreRetirement),
            "{label}"
        );
        assert_eq!(fail.raw_os_error(), Some(libc::EACCES), "{label}");
        assert_eq!(
            fail.primary.io_error().map(io::Error::kind),
            Some(io::ErrorKind::PermissionDenied),
            "{label}"
        );
        assert_eq!(fail.planned, 1, "{label}");
        assert_eq!(fail.completed, Progress::default(), "{label}");
    }

    assert_eq!(receipt.primary.stage, "open_donor");
    assert_eq!(receipt.primary.path, donor.join("a"));
    assert_eq!(receipt.primary.relative, PathBuf::from("a"));
    assert_eq!(receipt.primary.side, Some(FailureSide::Donor));
    assert_eq!(
        receipt.primary.disposition,
        Some(FailureDisposition::PreRetirement)
    );
    assert_eq!(receipt.primary.category, "io");
    assert_eq!(receipt.primary.raw_os_error, Some(libc::EACCES));
    assert_eq!(receipt.planned, 1);
    assert_eq!(receipt.visible_completed, 0);
    assert_eq!(receipt.completed, Progress::default());

    // Actual disk state: old target survived intact.
    assert_eq!(
        fs::symlink_metadata(target.join("a")).unwrap().ino(),
        orig_ino
    );
    assert_eq!(fs::read(target.join("a")).unwrap(), b"old-target-bytes");
}

#[cfg(target_os = "linux")]
#[test]
fn real_btrfs_nocow_direct_replace_reports_retired_unfilled_and_einval() {
    let s = Scratch::new("btrfs-nocow");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir_all(&donor).unwrap();
    fs::create_dir_all(&target).unwrap();

    let chattr_ok = Command::new("chattr")
        .arg("+C")
        .arg(&target)
        .status()
        .is_ok_and(|st| st.success());
    if !chattr_ok {
        eprintln!("SKIPPED: chattr +C unavailable on scratch filesystem");
        return;
    }

    let donor_bytes: Vec<u8> = (0..(64 * 1024))
        .map(|i| ((i * 73 + 19) & 0xff) as u8)
        .collect();
    write_file(donor.join("a"), &donor_bytes);

    let probe = target.join("probe.tmp");
    let probe_incompat = {
        let src_f = fs::File::open(donor.join("a")).unwrap();
        let dst_f = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&probe)
            .unwrap();
        let is_err = rustix::fs::ioctl_ficlone(&dst_f, &src_f).is_err();
        drop(dst_f);
        let _ = fs::remove_file(&probe);
        is_err
    };
    if !probe_incompat {
        eprintln!("SKIPPED: scratch filesystem does not fail FICLONE into +C target");
        return;
    }

    // 1. Raw SyncStream (DirectReplace + ReflinkRequired)
    write_file(target.join("a"), b"old-target-bytes");
    let stream_report = SyncStream::bind(
        ObserveAll::default(),
        MirrorEffectPolicy::default(),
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
        !target.join("a").exists(),
        "DirectReplace retired target before EINVAL"
    );

    let lane = &stream_report.lanes[0];
    let projected = lane
        .project_failure_with_roots(&donor, &target)
        .expect("failed lane projects Failure");
    let receipt = lane
        .project_failure_receipt_with_roots(&donor, &target)
        .expect("failed lane projects Receipt");

    // 2. facade::mirror on freshly restored target
    write_file(target.join("a"), b"old-target-bytes");
    let facade_fail = mirror(&donor, &target, CopyPolicy::ReflinkRequired)
        .expect_err("ReflinkRequired into +C must fail");
    assert!(!target.join("a").exists());

    for (label, fail) in [("stream", &projected), ("facade", &facade_fail)] {
        assert_eq!(fail.primary.operation, "reflink_file", "{label}");
        assert_eq!(fail.primary.path, target.join("a"), "{label}");
        assert_eq!(fail.side(), Some(FailureSide::Target), "{label}");
        assert_eq!(
            fail.disposition(),
            Some(FailureDisposition::RetiredUnfilled),
            "{label}"
        );
        assert_eq!(fail.raw_os_error(), Some(libc::EINVAL), "{label}");
        assert_eq!(fail.planned, 1, "{label}");
        assert_eq!(fail.completed.files_reflinked, 0, "{label}");
        assert_eq!(fail.completed.files_copied, 0, "{label}");
        let io_err = fail
            .primary
            .cause
            .source()
            .and_then(|src| src.downcast_ref::<io::Error>())
            .expect("EffectFailureCause::source retains io::Error");
        assert_eq!(io_err.raw_os_error(), Some(libc::EINVAL), "{label}");
    }

    assert_eq!(receipt.primary.stage, "reflink_file");
    assert_eq!(receipt.primary.path, target.join("a"));
    assert_eq!(receipt.primary.side, Some(FailureSide::Target));
    assert_eq!(
        receipt.primary.disposition,
        Some(FailureDisposition::RetiredUnfilled)
    );
    assert_eq!(receipt.primary.category, "io");
    assert_eq!(receipt.primary.raw_os_error, Some(libc::EINVAL));
    assert_eq!(receipt.planned, 1);
    assert_eq!(receipt.visible_completed, 0);
}

#[cfg(target_os = "linux")]
#[test]
fn direct_replace_ensure_shared_unmet_preserves_install_credit_and_disposition() {
    if !diff_dirs_transfer_sync::pair_sharing_backend_available() {
        eprintln!("SKIPPED: pair_sharing backend unavailable");
        return;
    }
    let s = Scratch::new("installed-verif-unmet");
    let donor = s.path("donor");
    let target = s.path("target");
    // Tiny payload is stored inline on Btrfs, so reflink succeeds while FIEMAP returns Unknown/Inline ->
    // VerifyRepairedShared with UnknownSharingAction::Renew installs and then fails strict post-install verification.
    write_file(donor.join("tiny.bin"), b"inline-small-payload");
    mirror(&donor, &target, CopyPolicy::Copy).unwrap();

    let probe = diff_dirs_transfer_sync::probe_pair_sharing_fresh(
        &donor.join("tiny.bin"),
        &target.join("tiny.bin"),
    )
    .unwrap();
    if !matches!(
        probe.map(|p| p.verdict),
        Some(diff_dirs_transfer_sync::SharingVerdict::Unknown(_))
    ) {
        eprintln!(
            "SKIPPED: scratch fs does not produce Unknown sharing verdict on tiny inline file ({probe:?})"
        );
        return;
    }

    let policy = MirrorEffectPolicy::default()
        .with_replace_mode(ReplaceMode::DirectReplace)
        .with_sharing_policy(SharingPolicy::VerifyRepairedShared {
            require_private_inode: false,
            on_unknown: UnknownSharingAction::Renew,
        });

    let report = SyncStream::bind(
        ObserveAll::default(),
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

    let lane = &report.lanes[0];
    let fail = lane
        .project_failure_with_roots(&donor, &target)
        .expect("VerifyRepairedShared must fail on unmet verification");
    let receipt = lane
        .project_failure_receipt_with_roots(&donor, &target)
        .expect("receipt expected");

    assert_eq!(fail.side(), Some(FailureSide::Target));
    assert_eq!(
        fail.disposition(),
        Some(FailureDisposition::InstalledVerificationUnmet)
    );
    assert_eq!(fail.primary.path, target.join("tiny.bin"));
    assert_eq!(fail.planned, 1);
    assert_eq!(
        fail.completed.files_reflinked, 1,
        "install credit must be preserved"
    );
    assert_eq!(
        receipt.primary.disposition,
        Some(FailureDisposition::InstalledVerificationUnmet)
    );
    assert_eq!(receipt.visible_completed, 1);
    assert_eq!(receipt.completed.files_reflinked, 1);
    assert_eq!(
        fs::read(target.join("tiny.bin")).unwrap(),
        b"inline-small-payload"
    );
}

#[test]
fn published_wrapper_cleanup_failed_preserves_published_root_credit_and_secondary_causes() {
    let s = Scratch::new("published-cleanup-failed");
    let donor = s.path("donor");
    let target = s.path("target"); // absent target root under 0755 parent -> Tier 2 PrivateStage wrapper
    write_file(donor.join("file.txt"), b"published-payload");
    set_mode(s.dir.path(), 0o755);

    let faults = StreamFaults::new();
    faults.inject_wrapper_cleanup_error("", "injected wrapper rmdir failure");
    faults.inject_cleanup_error("", "injected root unwind cleanup failure");

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target,
            ScopeOptions {
                copy_policy: CopyPolicy::Copy,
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

    let lane = &report.lanes[0];
    let fail = lane
        .project_failure_with_roots(&donor, &target)
        .expect("wrapper cleanup fault fails lane");
    let receipt = lane
        .project_failure_receipt_with_roots(&donor, &target)
        .expect("receipt expected");

    assert_eq!(fail.side(), Some(FailureSide::Target));
    assert_eq!(
        fail.disposition(),
        Some(FailureDisposition::PublishedCleanupFailed)
    );
    assert_eq!(fail.primary.operation, "remove_private_wrapper");
    assert_eq!(fail.primary.path, target);
    assert_eq!(fail.completed.files_copied, 1);
    assert_eq!(fail.completed.directories_created, 1);
    assert_eq!(receipt.published_roots, 1);
    assert_eq!(receipt.visible_completed, 2);
    assert_eq!(
        receipt.primary.disposition,
        Some(FailureDisposition::PublishedCleanupFailed)
    );
    assert_eq!(
        fail.secondary.len(),
        1,
        "ordered secondary cleanup error must survive"
    );
    assert_eq!(fail.secondary.len(), receipt.secondary.len());
    assert_eq!(receipt.secondary[0].stage, "cleanup");
    assert_eq!(receipt.secondary[0].side, Some(FailureSide::Target));
    assert_eq!(
        receipt.secondary[0].disposition,
        Some(FailureDisposition::PublishedCleanupFailed)
    );
    assert_eq!(
        fs::read(target.join("file.txt")).unwrap(),
        b"published-payload"
    );
}

#[test]
fn failure_after_successful_sibling_preserves_earlier_work_and_ordered_secondary() {
    let s = Scratch::new("sibling-then-fail");
    let donor = s.path("donor");
    let target = s.path("target");
    write_file(donor.join("a_ok"), b"first-sibling");
    write_file(donor.join("b_fail"), b"second-sibling");
    write_file(target.join("b_fail"), b"old-b");
    set_mode(donor.join("b_fail"), 0o000);

    let faults = StreamFaults::new();
    faults.inject_cleanup_error("", "secondary unwind fault");

    let report = SyncStream::bind(
        ObserveAll::default(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target,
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
    set_mode(donor.join("b_fail"), 0o644);

    let lane = &report.lanes[0];
    let fail = lane
        .project_failure_with_roots(&donor, &target)
        .expect("must fail on b_fail");
    let receipt = lane
        .project_failure_receipt_with_roots(&donor, &target)
        .expect("receipt expected");

    assert_eq!(fail.primary.operation, "open_donor");
    assert_eq!(fail.primary.path, donor.join("b_fail"));
    assert_eq!(fail.side(), Some(FailureSide::Donor));
    assert_eq!(fail.disposition(), Some(FailureDisposition::PreRetirement));
    assert_eq!(fail.planned, 2);
    assert_eq!(
        fail.completed.files_copied, 1,
        "earlier sibling copy must remain credited"
    );
    assert_eq!(fail.secondary.len(), 1);
    assert_eq!(fail.secondary[0].operation, "cleanup");
    assert_eq!(fail.secondary[0].side(), Some(FailureSide::Target));
    assert_eq!(receipt.planned, 2);
    assert_eq!(receipt.visible_completed, 1);
    assert_eq!(receipt.completed.files_copied, 1);
    assert_eq!(receipt.secondary.len(), 1);
    assert_eq!(receipt.secondary[0].stage, "cleanup");
    assert_eq!(fs::read(target.join("a_ok")).unwrap(), b"first-sibling");
    assert_eq!(fs::read(target.join("b_fail")).unwrap(), b"old-b");
}

#[cfg(feature = "experimental-continuation")]
#[test]
fn resumed_failed_lane_preserves_structured_receipt_and_missing_checkpoint_evidence_stays_none() {
    let s = Scratch::new("resumed-failed-lane");
    let donor = s.path("donor");
    let target_a = s.path("target-a");
    let target_b = s.path("target-b");
    write_file(donor.join("d1/bad"), b"donor-unreadable-longer");
    write_file(donor.join("d2/good"), b"good-payload");
    write_file(target_a.join("d1/bad"), b"target-a-old");
    fs::create_dir_all(&target_b).unwrap();
    // Make d1/bad unreadable ONLY for lane A by failing lane A via write fault on d1/bad?
    // Even better: chmod 000 donor/d1/bad fails both lanes if both touch it, so keep d1/bad readable
    // on lane B and inject a fault on lane A while lane B continues!
    let faults_a = StreamFaults::new();
    faults_a.inject_write_error("d1/bad", "injected lane-a write failure");

    let stream = SyncStream::bind(
        ObserveAll::default(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(
                &target_a,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    faults: faults_a,
                    ..ScopeOptions::default()
                },
            ),
            StreamLaneSpec::writer(&target_b, ScopeOptions::default()),
        ],
        SyncStreamConfig {
            fail_policy: FailPolicy::ContinueOtherLanes,
            ..SyncStreamConfig::default()
        },
    )
    .unwrap();

    let mut q = QuiescentSync::from_stream(stream);
    // Step until lane 0 has failed and cleaned up while lane 1 still has work (d2).
    let mut paused: Option<PartsV7<()>> = None;
    for _ in 0..32 {
        if !q.step_once().unwrap() {
            break;
        }
        let snap = q.report_snapshot();
        if matches!(
            snap.lanes[0].outcome,
            diff_dirs_tree_compare::LaneOutcome::Failed { .. }
        ) && let PauseStatus::Paused(parts) = q.pause().unwrap()
        {
            paused = Some(parts);
            break;
        }
    }
    let parts = paused.expect("should pause with lane 0 failed and lane 1 active");
    let json = serde_json::to_string(&parts).unwrap();

    // 1. Round-trip PartsV7 with preserved SavedEffectError.
    let restored: PartsV7<()> = serde_json::from_str(&json).unwrap();
    let resumed = QuiescentSync::resume(
        restored,
        ObserveAll::default(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap()
    .into_stream()
    .run_to_completion()
    .unwrap();

    let lane0 = &resumed.lanes[0];
    let fail = lane0
        .project_failure_with_roots(&donor, &target_a)
        .expect("resumed failed lane projects Failure");
    let receipt = lane0
        .project_failure_receipt_with_roots(&donor, &target_a)
        .expect("resumed failed lane projects Receipt");
    assert_eq!(fail.primary.operation, "write");
    assert_eq!(fail.primary.path, target_a.join("d1/bad"));
    assert_eq!(fail.side(), Some(FailureSide::Target));
    assert_eq!(fail.disposition(), Some(FailureDisposition::PreRetirement));
    assert_eq!(fail.effect_kind(), Some(&EffectErrorKind::InjectedFault));
    assert_eq!(fail.planned, 2); // CreateDir(d2) at root + ReplaceLeaf(d1/bad) in d1
    assert_eq!(receipt.primary.stage, "write");
    assert_eq!(receipt.primary.side, Some(FailureSide::Target));
    assert_eq!(
        receipt.primary.disposition,
        Some(FailureDisposition::PreRetirement)
    );
    assert_eq!(receipt.primary.category, "injected_fault");
    assert_eq!(fs::read(target_b.join("d2/good")).unwrap(), b"good-payload");

    // 2. Simulate an older PartsV7 lacking `primary_effect_error`: disposition and side MUST be None!
    let mut legacy_val: serde_json::Value = serde_json::from_str(&json).unwrap();
    legacy_val["lanes"][0]
        .as_object_mut()
        .unwrap()
        .remove("primary_effect_error");
    let mut legacy_parts: PartsV7<()> = serde_json::from_value(legacy_val).unwrap();
    let target_b2 = s.path("target-b2");
    fs::create_dir_all(&target_b2).unwrap();
    legacy_parts.lanes[1].target_root = target_b2.clone();
    let legacy_resumed = QuiescentSync::resume(
        legacy_parts,
        ObserveAll::default(),
        MirrorEffectPolicy::default(),
        WalkerConfig::default(),
    )
    .unwrap()
    .into_stream()
    .run_to_completion()
    .unwrap();

    let legacy_fail = legacy_resumed.lanes[0]
        .project_failure_with_roots(&donor, &target_a)
        .expect("legacy failed lane projects Failure");
    let legacy_receipt = legacy_resumed.lanes[0]
        .project_failure_receipt_with_roots(&donor, &target_a)
        .expect("legacy failed lane projects Receipt");
    assert_eq!(
        legacy_fail.disposition(),
        None,
        "missing checkpoint evidence must NOT fabricate PreRetirement"
    );
    assert_eq!(legacy_fail.side(), None);
    assert_eq!(legacy_receipt.primary.disposition, None);
    assert_eq!(legacy_receipt.primary.side, None);
}

#[test]
fn tag_only_directory_xattr_change_is_counted_and_quiet_repeat_is_zero() {
    let s = Scratch::new("tag-only-dir-xattr");
    let donor = s.path("donor");
    let target = s.path("target");
    fs::create_dir_all(donor.join("cache")).unwrap();
    fs::create_dir_all(target.join("cache")).unwrap();

    if !try_set_user_xattr(&donor.join("cache"), b"user.review", b"abc") {
        eprintln!("SKIPPED: user.* xattrs unsupported on scratch filesystem");
        return;
    }

    let xattr_policy = XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly);
    let first = SyncStream::bind(
        ObserveAll::default(),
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

    let acc1 = &first.lanes[0].accounting;
    assert_eq!(
        acc1.xattrs_conformed, 1,
        "tag-only directory xattr change must count 1"
    );
    assert_eq!(
        acc1.progress,
        Progress::default(),
        "namespace copy/create counts remain zero"
    );
    assert_eq!(
        read_xattrs_nofollow(&target.join("cache"), XattrNamespace::UserOnly).unwrap(),
        XattrObservation::Supported(
            read_xattrs_nofollow(&donor.join("cache"), XattrNamespace::UserOnly)
                .unwrap()
                .as_set()
                .unwrap()
                .clone()
        )
    );

    // Quiet repeat: zero xattr conformance work!
    let repeat = SyncStream::bind(
        ObserveAll::default(),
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
    assert_eq!(
        repeat.lanes[0].accounting.xattrs_conformed, 0,
        "quiet repeat must report 0"
    );
    assert_eq!(repeat.lanes[0].accounting.progress, Progress::default());
}

/// Regression (`recheck2` P1): paired sharing probe (`probe_pair_sharing`) MUST preserve typed
/// donor vs target attribution when either side returns `EACCES`, and changed-file donor `EACCES`
/// must continue attributing to `FailureSide::Donor` (`open_donor`).
#[cfg(all(target_os = "linux", feature = "file-comparison"))]
#[test]
fn paired_sharing_probe_and_changed_file_preserve_donor_vs_target_error_side() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::time::{Duration, SystemTime};

    if unsafe { libc::geteuid() } == 0 {
        eprintln!("SKIPPED: running as root bypasses chmod 0000");
        return;
    }

    struct RestoreMode(PathBuf);
    impl Drop for RestoreMode {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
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

    let policy = MirrorEffectPolicy::default().with_sharing_policy(
        SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Keep,
        },
    );
    let opts = ScopeOptions {
        copy_policy: CopyPolicy::ReflinkRequired,
        ..ScopeOptions::default()
    };

    // 1. Equal file with donor chmod 0000 -> FailureSide::Donor and donor path in Issue + Receipt!
    {
        let s = Scratch::new("probe-pair-sharing-donor-eacces");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("cache/item"), &[b'x'; 64]);
        write_file(target.join("cache/item"), &[b'x'; 64]);
        set_mtime(&donor.join("cache/item"));
        set_mtime(&target.join("cache/item"));
        let old_target_ino = fs::symlink_metadata(target.join("cache/item"))
            .unwrap()
            .ino();

        let _restore = RestoreMode(donor.join("cache/item"));
        set_mode(donor.join("cache/item"), 0o000);

        let report = SyncStream::bind(
            ObserveAll::default(),
            policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts.clone())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        let fail = lane
            .project_failure_with_roots(&donor, &target)
            .expect("donor EACCES during probe_pair_sharing must fail");
        let receipt = lane
            .project_failure_receipt_with_roots(&donor, &target)
            .expect("receipt expected");

        assert_eq!(fail.primary.operation, "probe_pair_sharing");
        assert_eq!(fail.side(), Some(FailureSide::Donor));
        assert_eq!(fail.disposition(), Some(FailureDisposition::PreRetirement));
        assert_eq!(fail.primary.path, donor.join("cache/item"));
        assert_eq!(fail.raw_os_error(), Some(libc::EACCES));

        assert_eq!(receipt.primary.stage, "probe_pair_sharing");
        assert_eq!(receipt.primary.side, Some(FailureSide::Donor));
        assert_eq!(
            receipt.primary.disposition,
            Some(FailureDisposition::PreRetirement)
        );
        assert_eq!(receipt.primary.path, donor.join("cache/item"));
        assert_eq!(receipt.primary.relative, PathBuf::from("cache/item"));
        assert_eq!(receipt.primary.raw_os_error, Some(libc::EACCES));
        assert_eq!(
            fs::symlink_metadata(target.join("cache/item"))
                .unwrap()
                .ino(),
            old_target_ino,
            "old target inode must survive pre-retirement donor probe error"
        );
    }

    // 2. Equal file with target chmod 0000 -> FailureSide::Target and target path in Issue + Receipt!
    {
        let s = Scratch::new("probe-pair-sharing-target-eacces");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("cache/item"), &[b'x'; 64]);
        write_file(target.join("cache/item"), &[b'x'; 64]);
        set_mtime(&donor.join("cache/item"));
        set_mtime(&target.join("cache/item"));
        let old_target_ino = fs::symlink_metadata(target.join("cache/item"))
            .unwrap()
            .ino();

        let _restore = RestoreMode(target.join("cache/item"));
        set_mode(target.join("cache/item"), 0o000);

        let report = SyncStream::bind(
            ObserveAll::default(),
            policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts.clone())],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        let fail = lane
            .project_failure_with_roots(&donor, &target)
            .expect("target EACCES during probe_pair_sharing must fail");
        let receipt = lane
            .project_failure_receipt_with_roots(&donor, &target)
            .expect("receipt expected");

        assert_eq!(fail.primary.operation, "probe_pair_sharing");
        assert_eq!(fail.side(), Some(FailureSide::Target));
        assert_eq!(fail.disposition(), Some(FailureDisposition::PreRetirement));
        assert_eq!(fail.primary.path, target.join("cache/item"));
        assert_eq!(fail.raw_os_error(), Some(libc::EACCES));

        assert_eq!(receipt.primary.stage, "probe_pair_sharing");
        assert_eq!(receipt.primary.side, Some(FailureSide::Target));
        assert_eq!(
            receipt.primary.disposition,
            Some(FailureDisposition::PreRetirement)
        );
        assert_eq!(receipt.primary.path, target.join("cache/item"));
        assert_eq!(receipt.primary.relative, PathBuf::from("cache/item"));
        assert_eq!(receipt.primary.raw_os_error, Some(libc::EACCES));
        assert_eq!(
            fs::symlink_metadata(target.join("cache/item"))
                .unwrap()
                .ino(),
            old_target_ino
        );
    }

    // 3. Changed file with donor chmod 0000 -> open_donor, FailureSide::Donor, donor path.
    {
        let s = Scratch::new("changed-file-donor-eacces");
        let donor = s.path("donor");
        let target = s.path("target");
        write_file(donor.join("cache/item"), &[b'd'; 80]);
        write_file(target.join("cache/item"), &[b't'; 64]);
        let old_target_ino = fs::symlink_metadata(target.join("cache/item"))
            .unwrap()
            .ino();

        let _restore = RestoreMode(donor.join("cache/item"));
        set_mode(donor.join("cache/item"), 0o000);

        let report = SyncStream::bind(
            ObserveAll::default(),
            policy,
            &donor,
            vec![StreamLaneSpec::writer(&target, opts)],
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        let lane = &report.lanes[0];
        let fail = lane
            .project_failure_with_roots(&donor, &target)
            .expect("donor EACCES on changed file must fail");
        let receipt = lane
            .project_failure_receipt_with_roots(&donor, &target)
            .expect("receipt expected");

        assert_eq!(fail.primary.operation, "open_donor");
        assert_eq!(fail.side(), Some(FailureSide::Donor));
        assert_eq!(fail.disposition(), Some(FailureDisposition::PreRetirement));
        assert_eq!(fail.primary.path, donor.join("cache/item"));
        assert_eq!(fail.raw_os_error(), Some(libc::EACCES));

        assert_eq!(receipt.primary.stage, "open_donor");
        assert_eq!(receipt.primary.side, Some(FailureSide::Donor));
        assert_eq!(receipt.primary.path, donor.join("cache/item"));
        assert_eq!(receipt.primary.raw_os_error, Some(libc::EACCES));
        assert_eq!(
            fs::symlink_metadata(target.join("cache/item"))
                .unwrap()
                .ino(),
            old_target_ino
        );
    }
}

/// Regression (`recheck2` wire gap): `IssueReceipt::{path, relative}` on `LaneFailureReceipt`
/// MUST serialize and deserialize losslessly through `serde_json` for non-UTF-8 Unix filenames
/// (both primary and secondary receipts), while keeping ordinary UTF-8 paths readable as JSON strings.
#[cfg(unix)]
#[test]
fn lane_failure_receipt_lossless_serde_json_for_non_utf8_and_utf8_paths() {
    use diff_dirs_transfer_sync::LaneFailureReceipt;
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let s = Scratch::new("receipt-non-utf8-json");
    let donor = s.path("donor");
    let target_bad = s.path("target_bad");
    let target_ok = s.path("target_ok");

    let non_utf8_dir = OsStr::from_bytes(b"dir_\xfe");
    let non_utf8_file = OsStr::from_bytes(b"x\xff");
    let non_utf8_rel = PathBuf::from(non_utf8_dir).join(non_utf8_file);

    fs::create_dir_all(donor.join(non_utf8_dir)).unwrap();
    fs::write(donor.join(&non_utf8_rel), b"payload-non-utf8").unwrap();
    fs::write(donor.join("normal.txt"), b"payload-utf8").unwrap();
    fs::create_dir_all(target_bad.join(non_utf8_dir)).unwrap();
    fs::create_dir_all(&target_ok).unwrap();

    // Inject both a write failure on the non-UTF-8 file AND a directory cleanup failure on its
    // non-UTF-8 parent directory so BOTH primary and secondary receipts carry raw non-UTF-8 bytes!
    let faults = StreamFaults::new();
    faults.inject_write_error(&non_utf8_rel, "injected write error on non-utf8 leaf");
    faults.inject_cleanup_error(
        PathBuf::from(non_utf8_dir),
        "injected cleanup error on non-utf8 dir",
    );

    let report = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(
                &target_bad,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    faults,
                    ..ScopeOptions::default()
                },
            ),
            StreamLaneSpec::writer(&target_ok, ScopeOptions::default()),
        ],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    // Healthy peer succeeds with exact non-UTF-8 file bytes.
    assert_eq!(
        report.lanes[1].outcome,
        diff_dirs_tree_compare::LaneOutcome::Completed
    );
    assert_eq!(
        fs::read(target_ok.join(&non_utf8_rel)).unwrap(),
        b"payload-non-utf8"
    );

    // Failed lane projects a receipt carrying non-UTF-8 primary + secondary paths and round-trips
    // losslessly through serde_json!
    let receipt = report.lanes[0]
        .project_failure_receipt(&donor)
        .expect("failed lane must project receipt");
    assert_eq!(
        receipt.primary.relative.as_os_str().as_bytes(),
        non_utf8_rel.as_os_str().as_bytes()
    );
    assert_eq!(
        receipt.primary.path.as_os_str().as_bytes(),
        target_bad.join(&non_utf8_rel).as_os_str().as_bytes()
    );
    assert!(
        !receipt.secondary.is_empty(),
        "expected secondary cleanup receipt on non-utf8 dir"
    );
    assert_eq!(
        receipt.secondary[0].relative.as_os_str().as_bytes(),
        non_utf8_dir.as_bytes()
    );
    assert_eq!(
        receipt.secondary[0].path.as_os_str().as_bytes(),
        target_bad.join(non_utf8_dir).as_os_str().as_bytes()
    );

    let json_bytes = serde_json::to_vec(&receipt).expect("non-utf8 receipt must serialize to JSON");
    let decoded: LaneFailureReceipt =
        serde_json::from_slice(&json_bytes).expect("non-utf8 receipt must deserialize from JSON");
    assert_eq!(decoded, receipt);
    assert_eq!(
        decoded.primary.path.as_os_str().as_bytes(),
        target_bad.join(&non_utf8_rel).as_os_str().as_bytes()
    );
    assert_eq!(
        decoded.primary.relative.as_os_str().as_bytes(),
        non_utf8_rel.as_os_str().as_bytes()
    );
    assert_eq!(
        decoded.secondary[0].path.as_os_str().as_bytes(),
        target_bad.join(non_utf8_dir).as_os_str().as_bytes()
    );
    assert_eq!(
        decoded.secondary[0].relative.as_os_str().as_bytes(),
        non_utf8_dir.as_bytes()
    );

    // Ordinary UTF-8 paths remain readable as plain JSON strings and round-trip identically.
    let utf8_faults = StreamFaults::new();
    utf8_faults.inject_write_error("normal.txt", "injected write error on utf8 leaf");
    let target_utf8 = s.path("target_utf8");
    fs::create_dir_all(&target_utf8).unwrap();
    let utf8_rep = SyncStream::bind(
        ObserveAll::including_one_sided(),
        MirrorEffectPolicy::default(),
        &donor,
        vec![StreamLaneSpec::writer(
            &target_utf8,
            ScopeOptions {
                copy_policy: CopyPolicy::Copy,
                faults: utf8_faults,
                ..ScopeOptions::default()
            },
        )],
        SyncStreamConfig::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    let utf8_receipt = utf8_rep.lanes[0]
        .project_failure_receipt(&donor)
        .expect("utf8 failure receipt");
    let utf8_value = serde_json::to_value(&utf8_receipt).expect("serialize utf8 receipt");
    assert!(
        utf8_value["primary"]["relative"].is_string(),
        "valid UTF-8 relative path must serialize as plain JSON string, got: {utf8_value}"
    );
    assert!(
        utf8_value["primary"]["path"].is_string(),
        "valid UTF-8 bound path must serialize as plain JSON string, got: {utf8_value}"
    );
    let utf8_roundtrip: LaneFailureReceipt =
        serde_json::from_value(utf8_value).expect("deserialize utf8 receipt");
    assert_eq!(utf8_roundtrip, utf8_receipt);
}
