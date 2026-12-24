use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use diff_dirs_examples_reconcile::transport;
use diff_dirs_transfer_sync::PARTS_V7_VERSION;
use serde_json::Value;

struct Fixture {
    _owned: tempfile::TempDir,
    source: PathBuf,
    a: PathBuf,
    b: PathBuf,
    cursor: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let scratch =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/example-reconcile");
        fs::create_dir_all(&scratch).unwrap();
        let owned = tempfile::tempdir_in(fs::canonicalize(&scratch).unwrap()).unwrap();
        let source = owned.path().join("source");
        let a = owned.path().join("a");
        let b = owned.path().join("b");
        for p in [&source, &a, &b] {
            fs::create_dir(p).unwrap();
        }
        let cursor = owned.path().join("cursor.json");
        Self {
            _owned: owned,
            source,
            a,
            b,
            cursor,
        }
    }

    fn paired(&self, rel: &str) {
        for p in [&self.source, &self.a, &self.b] {
            fs::create_dir_all(p.join(rel)).unwrap();
        }
    }

    fn start_args(&self, steps: usize, drain: bool) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "start".into(),
            "--source".into(),
            self.source.clone().into(),
            "--target".into(),
            assignment("A", &self.a),
            "--target".into(),
            assignment("B", &self.b),
            "--copy-policy".into(),
            "copy".into(),
            "--cursor".into(),
            self.cursor.clone().into(),
            "--steps".into(),
            steps.to_string().into(),
        ];
        if drain {
            args.push("--drain".into());
        }
        args
    }

    fn resume_args(&self, steps: usize, drain: bool) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "resume".into(),
            "--cursor".into(),
            self.cursor.clone().into(),
            "--steps".into(),
            steps.to_string().into(),
        ];
        if drain {
            args.push("--drain".into());
        }
        args
    }

    fn invoke(&self, args: Vec<OsString>, code: i32) -> Value {
        let out = invoke(args);
        assert_eq!(
            out.status.code(),
            Some(code),
            "stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

fn assignment(id: &str, path: &Path) -> OsString {
    let mut value = OsString::from(format!("{id}="));
    value.push(path);
    value
}

fn invoke(args: Vec<OsString>) -> Output {
    Command::new(env!("CARGO_BIN_EXE_reconcile"))
        .args(args)
        .output()
        .unwrap()
}

fn file(path: impl AsRef<Path>, bytes: &[u8]) {
    let p = path.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, bytes).unwrap();
}

#[test]
fn fresh_process_quiescent_pause_and_resume_completes_multi_receiver_cohort() {
    let f = Fixture::new();
    f.paired("d1");
    f.paired("d2");
    file(f.source.join("root.txt"), b"root");
    file(f.source.join("d1/a.txt"), b"from-d1");
    file(f.source.join("d2/b.txt"), b"from-d2");

    // Process 1: execute 1 step (root group) and pause at quiescent boundary.
    let first = f.invoke(f.start_args(1, false), 0);
    assert_eq!(first["stop"], "Paused");
    assert_eq!(first["checkpoint_written"], true);

    let (parts, policies) = transport::read(&f.cursor).unwrap();
    assert_eq!(parts.version, PARTS_V7_VERSION);
    assert_eq!(policies.len(), 2);
    assert!(!parts.frames.is_empty());

    // Process 2: fresh OS process resumes PartsV6 to completion!
    let second = f.invoke(f.resume_args(0, false), 0);
    assert_eq!(second["stop"], "Done");
    assert_eq!(second["reports"][0]["status"], "Completed");
    assert_eq!(second["reports"][1]["status"], "Completed");

    for dst in [&f.a, &f.b] {
        assert_eq!(fs::read(dst.join("root.txt")).unwrap(), b"root");
        assert_eq!(fs::read(dst.join("d1/a.txt")).unwrap(), b"from-d1");
        assert_eq!(fs::read(dst.join("d2/b.txt")).unwrap(), b"from-d2");
    }
}

#[test]
fn hard_step_budget_stops_before_pinned_create_dir_and_drain_settles_for_fresh_resume() {
    let f = Fixture::new();
    f.paired("later");
    file(f.source.join("absent_dir/nested/file.txt"), b"nested");
    file(f.source.join("later/tail.txt"), b"tail");

    // Without `--drain`, a hard `--steps 2` budget visits root (Step 1) and pauses cleanly at
    // the quiescent parent boundary BEFORE entering pinned `absent_dir` (`steps == 1`), leaving
    // a clean resumable cursor on the SAME fixture!
    let paused = f.invoke(f.start_args(2, false), 0);
    assert_eq!(paused["stop"], "Paused");
    assert_eq!(paused["steps"], 1);
    assert_eq!(paused["checkpoint_written"], true);
    assert!(!f.a.join("absent_dir").exists());
    assert!(!f.b.join("absent_dir").exists());

    // Resuming THAT SAME fixture to completion succeeds cleanly.
    let finished = f.invoke(f.resume_args(0, false), 0);
    assert_eq!(finished["stop"], "Done");
    for dst in [&f.a, &f.b] {
        assert_eq!(
            fs::read(dst.join("absent_dir/nested/file.txt")).unwrap(),
            b"nested"
        );
        assert_eq!(fs::read(dst.join("later/tail.txt")).unwrap(), b"tail");
    }

    // With `--drain`, Step 2 enters `absent_dir`, drains through closing `Step::Finish`, and
    // writes a fresh PartsV6 cursor before `later/`.
    let f2 = Fixture::new();
    f2.paired("later");
    file(f2.source.join("absent_dir/nested/file.txt"), b"nested");
    file(f2.source.join("later/tail.txt"), b"tail");
    let drained = f2.invoke(f2.start_args(2, true), 0);
    assert_eq!(drained["stop"], "DrainedPause");
    assert_eq!(drained["checkpoint_written"], true);

    // Fresh process resumes from drained PartsV6 and finishes `later/tail.txt`.
    let resumed = f2.invoke(f2.resume_args(0, false), 0);
    assert_eq!(resumed["stop"], "Done");
    for dst in [&f2.a, &f2.b] {
        assert_eq!(
            fs::read(dst.join("absent_dir/nested/file.txt")).unwrap(),
            b"nested"
        );
        assert_eq!(fs::read(dst.join("later/tail.txt")).unwrap(), b"tail");
    }
}

#[test]
fn three_invocation_hard_step_budget_converges_without_eexist_replay() {
    let f = Fixture::new();
    file(f.source.join("new/file"), b"hello-three-step");

    // Invocation 1: start --steps 1 (root accepted; `new` pending; cursor written).
    let first = f.invoke(
        vec![
            "start".into(),
            "--source".into(),
            f.source.clone().into(),
            "--target".into(),
            assignment("a", &f.a),
            "--copy-policy".into(),
            "copy".into(),
            "--cursor".into(),
            f.cursor.clone().into(),
            "--steps".into(),
            "1".into(),
        ],
        0,
    );
    assert_eq!(first["stop"], "Paused");
    assert_eq!(first["checkpoint_written"], true);
    assert!(!f.a.join("new").exists());

    // Invocation 2: resume --steps 1 (without --drain): stops cleanly BEFORE entering pinned `new`.
    let second = f.invoke(f.resume_args(1, false), 0);
    assert_eq!(second["stop"], "Paused");
    assert_eq!(second["steps"], 0);
    assert_eq!(second["checkpoint_written"], true);
    assert!(!f.a.join("new").exists());

    // Invocation 3: resume --steps 0 (unbounded): converges cleanly to Done exit 0 with zero EEXIST!
    let third = f.invoke(f.resume_args(0, false), 0);
    assert_eq!(third["stop"], "Done");
    assert_eq!(third["reports"][0]["status"], "Completed");
    assert_eq!(fs::read(f.a.join("new/file")).unwrap(), b"hello-three-step");
}

#[cfg(unix)]
#[test]
fn busy_pinned_region_reports_snapshot_progress_and_supersedes_stale_cursor() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new();
    f.paired("ro");
    f.paired("zz_later");
    file(f.source.join("ro/file.txt"), b"copied-in-readonly-dir");
    file(f.source.join("zz_later/tail.txt"), b"tail");
    fs::set_permissions(f.a.join("ro"), fs::Permissions::from_mode(0o550)).unwrap();

    // Invocation 1: start --steps 1 visits root (queues paired Visible `ro` and `zz_later`).
    let first = f.invoke(
        vec![
            "start".into(),
            "--source".into(),
            f.source.clone().into(),
            "--target".into(),
            assignment("a", &f.a),
            "--copy-policy".into(),
            "copy".into(),
            "--cursor".into(),
            f.cursor.clone().into(),
            "--steps".into(),
            "1".into(),
        ],
        0,
    );
    assert_eq!(first["stop"], "Paused");
    assert!(f.cursor.exists());

    // Invocation 2: resume --steps 1 enters paired `ro/`, relaxes 0550 -> 0750, copies `ro/file.txt`,
    // and hits the step budget while `ro/` is pinned (`WriteAccess::Relaxed`).
    let busy = f.invoke(f.resume_args(1, false), 0);
    assert_eq!(busy["stop"], "BusyPinnedRegion");
    assert_eq!(busy["checkpoint_written"], false);
    assert_eq!(busy["cursor_superseded"], true);
    assert!(
        !f.cursor.exists(),
        "stale pre-mutation cursor must be removed/superseded"
    );
    assert_eq!(
        busy["reports"][0]["visible_completed"], 1,
        "report_snapshot must honestly report visible work performed in open frame"
    );
    assert_eq!(busy["reports"][0]["completed"]["files_copied"], 1);
    assert_eq!(
        fs::read(f.a.join("ro/file.txt")).unwrap(),
        b"copied-in-readonly-dir"
    );
    assert_eq!(
        fs::metadata(f.a.join("ro")).unwrap().permissions().mode() & 0o777,
        0o550,
        "Drop backstop must restore 0550 mode on exit"
    );
    fs::set_permissions(f.a.join("ro"), fs::Permissions::from_mode(0o750)).unwrap();
}

#[test]
fn preserve_and_refusal_isolation_survive_fresh_process_continuation() {
    let f = Fixture::new();
    f.paired("d1");
    f.paired("d2");
    file(f.source.join("d1/ok.txt"), b"ok");
    file(f.a.join("d1/keep.txt"), b"keep-local-in-a");
    file(f.source.join("d2/bad.txt"), b"refused-in-a");

    let mut args = f.start_args(1, false);
    args.push("--preserve".into());
    args.push("A=d1/keep.txt".into());
    args.push("--refuse".into());
    args.push("A=d2/bad.txt".into());

    let first = f.invoke(args, 0);
    assert_eq!(first["stop"], "Paused");

    // Fresh process resumes: lane A fails at d2/bad.txt (exit code 2), lane B completes cleanly,
    // and A's preserved `d1/keep.txt` stays untouched!
    let second = f.invoke(f.resume_args(0, false), 2);
    assert_eq!(second["reports"][0]["status"], "Failed");
    assert_eq!(second["reports"][1]["status"], "Completed");
    assert_eq!(
        fs::read(f.a.join("d1/keep.txt")).unwrap(),
        b"keep-local-in-a"
    );
    assert_eq!(fs::read(f.b.join("d2/bad.txt")).unwrap(), b"refused-in-a");
}

#[test]
fn forward_only_v7_rejects_legacy_v6_and_v5_and_cursor_inside_roots() {
    let f = Fixture::new();
    file(f.source.join("a.txt"), b"a");

    // Cursor inside target root is refused before writes.
    let bad_cursor = f.a.join("cursor.json");
    let out = invoke(vec![
        "start".into(),
        "--source".into(),
        f.source.clone().into(),
        "--target".into(),
        assignment("A", &f.a),
        "--copy-policy".into(),
        "copy".into(),
        "--cursor".into(),
        bad_cursor.into(),
        "--steps".into(),
        "1".into(),
    ]);
    assert!(!out.status.success());
    assert!(!f.a.join("a.txt").exists());

    // Tampered legacy v6 and v5 cursors are both rejected cleanly on resume.
    let _ = f.invoke(f.start_args(0, false), 0);
    for old_ver in [6u32, 5u32] {
        let mut json: Value = serde_json::from_slice(&fs::read(&f.cursor).unwrap()).unwrap();
        json["version"] = serde_json::json!(old_ver);
        json["parts"]["version"] = serde_json::json!(old_ver);
        fs::write(&f.cursor, serde_json::to_vec(&json).unwrap()).unwrap();
        let bad_resume = invoke(f.resume_args(0, false));
        assert!(
            !bad_resume.status.success(),
            "legacy v{old_ver} cursor must be rejected"
        );
    }
}

#[test]
fn fresh_process_caller_prune_survives_pause_and_withholds_satisfaction() {
    let f = Fixture::new();
    f.paired("d1");
    f.paired("d2");
    file(f.source.join("d1/a.txt"), b"from-d1");
    file(f.source.join("d2/b.txt"), b"from-d2");

    // Process 1: visit root (queues d1 and d2), pause at quiescent boundary.
    let first = f.invoke(f.start_args(1, false), 0);
    assert_eq!(first["stop"], "Paused");

    // Process 2: prune pending children for lane A, take 0 steps (re-pause right after pruning!),
    // so caller_pruned_children MUST survive into Process 3 via PartsV7!
    let mut prune_args = f.resume_args(1, false);
    prune_args.push("--prune".into());
    prune_args.push("A".into());
    let second = f.invoke(prune_args, 0);
    assert_eq!(second["stop"], "Paused");

    // Process 3: finish to completion in a brand-new OS process.
    let third = f.invoke(f.resume_args(0, false), 0);
    assert_eq!(third["stop"], "Done");
    assert_eq!(third["reports"][0]["status"], "Completed");
    assert_eq!(
        third["reports"][0]["caller_pruned_children"], 2,
        "lane A caller_pruned_children must survive pause/resume"
    );
    assert_eq!(
        third["reports"][0]["satisfied"], false,
        "lane A abandoned required work and must NOT earn satisfaction after resume"
    );
    assert_eq!(third["reports"][1]["status"], "Completed");
    assert_eq!(third["reports"][1]["caller_pruned_children"], 0);
    assert_eq!(third["reports"][1]["satisfied"], true);
}

#[test]
fn fresh_process_resume_rejects_mutated_policy_descriptor_before_touching_disk() {
    let f = Fixture::new();
    f.paired("d1");
    file(f.source.join("d1/a.txt"), b"from-d1");
    file(f.a.join("d1/keep.txt"), b"keep-local");

    let mut start = f.start_args(1, false);
    start.push("--preserve".into());
    start.push("A=d1/keep.txt".into());
    let first = f.invoke(start, 0);
    assert_eq!(first["stop"], "Paused");

    // Mutate the cursor envelope's policies to drop A's preserve rule AND update the envelope
    // rule descriptor so only PartsV7's frozen observation_policy check catches the drift!
    let mut json: Value = serde_json::from_slice(&fs::read(&f.cursor).unwrap()).unwrap();
    let empty_rules = diff_dirs_examples_reconcile::Rules::default();
    json["policies"][0]["rules"] = serde_json::to_value(&empty_rules).unwrap();
    json["policies"][0]["descriptor"] = serde_json::json!(empty_rules.descriptor().unwrap());
    fs::write(&f.cursor, serde_json::to_vec(&json).unwrap()).unwrap();

    let bad = invoke(f.resume_args(0, false));
    assert!(
        !bad.status.success(),
        "changed policy must be rejected before resuming"
    );
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("observation_policy") || stderr.contains("mismatch"),
        "expected policy mismatch error, got stderr={stderr}"
    );
    assert_eq!(
        fs::read(f.a.join("d1/keep.txt")).unwrap(),
        b"keep-local",
        "rejected resume must NOT touch disk"
    );
    assert!(
        !f.a.join("d1/a.txt").exists(),
        "rejected resume must NOT copy pending files"
    );
}

#[test]
fn relative_roots_bound_at_start_modify_original_tree_when_resumed_from_other_cwd() {
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/example-reconcile");
    fs::create_dir_all(&scratch).unwrap();
    let owned = tempfile::tempdir_in(fs::canonicalize(&scratch).unwrap()).unwrap();
    let first = owned.path().join("first");
    let second = owned.path().join("second");
    let cursor = owned.path().join("cursor.json");

    for (dir, local_body) in [
        (&first, b"first-local".as_slice()),
        (&second, b"second-local".as_slice()),
    ] {
        fs::create_dir_all(dir.join("s/docs")).unwrap();
        fs::create_dir_all(dir.join("t/docs")).unwrap();
        file(dir.join("t/docs/local"), local_body);
    }

    // Start from `first/` with relative `s` and `t`, pausing after 1 step (root visit).
    let start_out = Command::new(env!("CARGO_BIN_EXE_reconcile"))
        .current_dir(&first)
        .args([
            OsString::from("start"),
            OsString::from("--source"),
            OsString::from("s"),
            OsString::from("--target"),
            OsString::from("A=t"),
            OsString::from("--copy-policy"),
            OsString::from("copy"),
            OsString::from("--steps"),
            OsString::from("1"),
            OsString::from("--cursor"),
            cursor.clone().into(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        start_out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&start_out.stdout),
        String::from_utf8_lossy(&start_out.stderr)
    );
    let start_json: Value = serde_json::from_slice(&start_out.stdout).unwrap();
    assert_eq!(start_json["stop"], "Paused");

    let (saved_parts, _) = transport::read(&cursor).unwrap();
    assert!(
        saved_parts.source_root.is_absolute(),
        "saved source_root must be absolute"
    );
    assert!(
        saved_parts.lanes[0].target_root.is_absolute(),
        "saved target_root must be absolute"
    );

    // Resume from `second/`: MUST modify `first/t/docs/local` and leave `second/t/docs/local` untouched!
    let resume_out = Command::new(env!("CARGO_BIN_EXE_reconcile"))
        .current_dir(&second)
        .args([
            OsString::from("resume"),
            OsString::from("--cursor"),
            cursor.clone().into(),
            OsString::from("--steps"),
            OsString::from("0"),
        ])
        .output()
        .unwrap();
    assert_eq!(
        resume_out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&resume_out.stdout),
        String::from_utf8_lossy(&resume_out.stderr)
    );
    let resume_json: Value = serde_json::from_slice(&resume_out.stdout).unwrap();
    assert_eq!(resume_json["stop"], "Done");
    assert_eq!(resume_json["reports"][0]["status"], "Completed");
    assert_eq!(resume_json["reports"][0]["satisfied"], true);
    assert!(
        !first.join("t/docs/local").exists(),
        "first/t/docs/local must be removed"
    );
    assert_eq!(
        fs::read(second.join("t/docs/local")).unwrap(),
        b"second-local",
        "second/t/docs/local must remain completely untouched!"
    );

    // Hand-crafted cursor with relative roots MUST be refused before touching disk.
    let mut bad_json: Value = serde_json::from_slice(&fs::read(&cursor).unwrap()).unwrap();
    bad_json["parts"]["source_root"] = serde_json::json!("s");
    bad_json["parts"]["lanes"][0]["target_root"] = serde_json::json!("t");
    let bad_cursor = owned.path().join("bad_relative_cursor.json");
    fs::write(&bad_cursor, serde_json::to_vec(&bad_json).unwrap()).unwrap();

    let bad_resume = Command::new(env!("CARGO_BIN_EXE_reconcile"))
        .current_dir(&second)
        .args([
            OsString::from("resume"),
            OsString::from("--cursor"),
            bad_cursor.into(),
            OsString::from("--steps"),
            OsString::from("0"),
        ])
        .output()
        .unwrap();
    assert!(
        !bad_resume.status.success(),
        "hand-crafted relative cursor must be refused"
    );
    assert_eq!(
        fs::read(second.join("t/docs/local")).unwrap(),
        b"second-local",
        "refused relative cursor must not touch second/"
    );
}

#[cfg(unix)]
#[test]
fn non_utf8_pending_directory_round_trips_cursor_json_losslessly() {
    use std::os::unix::ffi::OsStrExt;

    let f = Fixture::new();
    let bad_dir_name = std::ffi::OsStr::from_bytes(b"d-\xff");
    fs::create_dir_all(f.source.join(bad_dir_name)).unwrap();
    fs::create_dir_all(f.a.join(bad_dir_name)).unwrap();
    fs::create_dir_all(f.b.join(bad_dir_name)).unwrap();
    file(f.source.join("root.txt"), b"root-body");
    file(
        f.source.join(bad_dir_name).join("nested.txt"),
        b"nested-non-utf8",
    );

    // Process 1: visit root (copies root.txt, leaves physical paired `d-\xff` pending) and write JSON cursor.
    let first = f.invoke(f.start_args(1, false), 0);
    assert_eq!(first["stop"], "Paused");
    assert_eq!(first["checkpoint_written"], true);
    assert!(
        f.cursor.exists(),
        "cursor JSON must succeed with non-UTF-8 pending directory"
    );

    // Process 2: resume from JSON cursor and finish `d-\xff/nested.txt`.
    let second = f.invoke(f.resume_args(0, false), 0);
    assert_eq!(second["stop"], "Done");
    assert_eq!(second["reports"][0]["status"], "Completed");
    assert_eq!(second["reports"][1]["status"], "Completed");
    for dst in [&f.a, &f.b] {
        assert_eq!(fs::read(dst.join("root.txt")).unwrap(), b"root-body");
        assert_eq!(
            fs::read(dst.join(bad_dir_name).join("nested.txt")).unwrap(),
            b"nested-non-utf8"
        );
    }
}
