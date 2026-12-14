use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use diff_dirs_examples_reconcile::transport;
use diff_dirs_transfer_sync::PARTS_V6_VERSION;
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
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/example-reconcile");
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
    Command::new(env!("CARGO_BIN_EXE_reconcile")).args(args).output().unwrap()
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
    assert_eq!(parts.version, PARTS_V6_VERSION);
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
fn hard_pause_busy_inside_pinned_create_dir_and_drain_settles_for_fresh_resume() {
    let f = Fixture::new();
    f.paired("later");
    file(f.source.join("absent_dir/nested/file.txt"), b"nested");
    file(f.source.join("later/tail.txt"), b"tail");

    // Step 1 visits root (queues absent_dir + later); Step 2 enters absent_dir (pinned CreateDir!).
    let busy = f.invoke(f.start_args(2, false), 0);
    assert_eq!(busy["stop"], "BusyPinnedRegion");
    assert_eq!(busy["checkpoint_written"], false);

    // Re-running with --drain settles absent_dir through closing Step::Finish and writes PartsV6.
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
        assert_eq!(fs::read(dst.join("absent_dir/nested/file.txt")).unwrap(), b"nested");
        assert_eq!(fs::read(dst.join("later/tail.txt")).unwrap(), b"tail");
    }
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
    assert_eq!(fs::read(f.a.join("d1/keep.txt")).unwrap(), b"keep-local-in-a");
    assert_eq!(fs::read(f.b.join("d2/bad.txt")).unwrap(), b"refused-in-a");
}

#[test]
fn forward_only_v6_rejects_legacy_v5_and_cursor_inside_roots() {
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

    // Tampered version 5 cursor is rejected cleanly on resume.
    let _ = f.invoke(f.start_args(0, false), 0);
    let mut json: Value = serde_json::from_slice(&fs::read(&f.cursor).unwrap()).unwrap();
    json["version"] = serde_json::json!(5);
    fs::write(&f.cursor, serde_json::to_vec(&json).unwrap()).unwrap();
    let bad_resume = invoke(f.resume_args(0, false));
    assert!(!bad_resume.status.success());
}
