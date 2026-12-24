//! 81-case external paired comparison oracle (`diffdir-tree-evidence-cohort`).
//!
//! Codifies the 9x9 paired comparison oracle from
//! `design/performance-safety/recheck1.gpt63a.md` against the built `diff-dirs`
//! CLI (`--format json` JSONL output).
//!
//! Crosses all 9 entry states in both directions at a single basename (`x\xff`
//! on Unix; portable ASCII fallback on non-Unix):
//! 1. absent
//! 2. directory (containing a child file)
//! 3. regular file (base size, mtime, mode)
//! 4. mode-only variant (same size, mtime, bytes; different Unix mode)
//! 5. +1ns mtime variant (same size, bytes, mode; mtime + 1ns)
//! 6. size-changed variant (same mtime, mode; different size)
//! 7. different bytes at equal size & mtime (same stat key; different content)
//! 8. symlink to `a//b`
//! 9. symlink to `a/b`
//!
//! Independently computes expected exit code, immediate classifications, counts,
//! coverage (`state`, `complete`, `clean`, `topmost_divergent`, `changed_dirs`,
//! `pruned`), and `examined_directories` across all 81/81 pairs, plus a paired-
//! directory differing-child control confirming only `(Dir, Dir)` descends and
//! exposes children.

use std::ffi::OsString;
use std::fs::{self, File};
#[cfg(unix)]
use std::os::unix::ffi::OsStringExt;
#[cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

fn t0() -> SystemTime {
    UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_789)
}
fn t0_plus_1ns() -> SystemTime {
    UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_790)
}

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct Scratch {
    root: PathBuf,
    original: PathBuf,
    target: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Self {
        let base =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/cli-paired-oracle");
        fs::create_dir_all(&base).unwrap();
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let root = base.join(format!("{tag}-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let original = root.join("original");
        let target = root.join("target");
        fs::create_dir(&original).unwrap();
        fs::create_dir(&target).unwrap();
        Self {
            root,
            original,
            target,
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn oracle_entry_name() -> OsString {
    #[cfg(unix)]
    {
        OsString::from_vec(vec![b'x', 0xff])
    }
    #[cfg(not(unix))]
    {
        OsString::from("x_entry")
    }
}

fn oracle_entry_json() -> Value {
    #[cfg(unix)]
    {
        json!({ "encoding": "unix-bytes", "bytes": [120, 255] })
    }
    #[cfg(not(unix))]
    {
        Value::String("x_entry".to_string())
    }
}

fn write_file(path: &Path, bytes: &[u8], mode: u32, mtime: SystemTime) {
    fs::write(path, bytes).unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    #[cfg(not(unix))]
    let _ = mode;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Absent,
    Directory,
    FileBase,
    FileModeOnly,
    FileMtime1Ns,
    FileSizeDiff,
    FileBytesSameStat,
    SymlinkDoubleSlash,
    SymlinkSingleSlash,
}

impl State {
    const ALL: [Self; 9] = [
        Self::Absent,
        Self::Directory,
        Self::FileBase,
        Self::FileModeOnly,
        Self::FileMtime1Ns,
        Self::FileSizeDiff,
        Self::FileBytesSameStat,
        Self::SymlinkDoubleSlash,
        Self::SymlinkSingleSlash,
    ];

    fn is_leaf(self) -> bool {
        !matches!(self, Self::Absent | Self::Directory)
    }

    /// Documented default stat-key equivalence class for leaves:
    /// - Regular files compare by `(size, exact mtime)` only (ignoring mode and content bytes).
    /// - Symlinks compare by literal native target spelling (`a//b` != `a/b`).
    fn leaf_stat_key(self) -> Option<(u8, u64, SystemTime, &'static str)> {
        match self {
            Self::Absent | Self::Directory => None,
            Self::FileBase | Self::FileModeOnly | Self::FileBytesSameStat => Some((1, 4, t0(), "")),
            Self::FileMtime1Ns => Some((1, 4, t0_plus_1ns(), "")),
            Self::FileSizeDiff => Some((1, 5, t0(), "")),
            Self::SymlinkDoubleSlash => Some((2, 0, UNIX_EPOCH, "a//b")),
            Self::SymlinkSingleSlash => Some((2, 0, UNIX_EPOCH, "a/b")),
        }
    }

    fn materialize(self, dir: &Path, name: &OsString) {
        let p = dir.join(name);
        match self {
            Self::Absent => {}
            Self::Directory => {
                fs::create_dir(&p).unwrap();
                write_file(&p.join("child"), b"same-child", 0o644, t0());
            }
            Self::FileBase => write_file(&p, b"abcd", 0o644, t0()),
            Self::FileModeOnly => write_file(&p, b"abcd", 0o755, t0()),
            Self::FileMtime1Ns => write_file(&p, b"abcd", 0o644, t0_plus_1ns()),
            Self::FileSizeDiff => write_file(&p, b"abcde", 0o644, t0()),
            Self::FileBytesSameStat => write_file(&p, b"wxyz", 0o644, t0()),
            Self::SymlinkDoubleSlash => {
                #[cfg(unix)]
                symlink("a//b", &p).unwrap();
                #[cfg(not(unix))]
                write_file(&p, b"a//b", 0o644, t0());
            }
            Self::SymlinkSingleSlash => {
                #[cfg(unix)]
                symlink("a/b", &p).unwrap();
                #[cfg(not(unix))]
                write_file(&p, b"a/b", 0o644, t0());
            }
        }
    }
}

#[derive(Debug)]
struct ExpectedOutcome {
    exit_code: i32,
    files_changed: bool,
    files_added: bool,
    files_removed: bool,
    dirs_added: bool,
    dirs_removed: bool,
    examined_directories: u64,
}

impl ExpectedOutcome {
    fn compute(orig: State, target: State) -> Self {
        let mut out = Self {
            exit_code: 0,
            files_changed: false,
            files_added: false,
            files_removed: false,
            dirs_added: false,
            dirs_removed: false,
            examined_directories: 1,
        };
        match (orig, target) {
            (State::Absent, State::Absent) => {}
            (State::Directory, State::Directory) => {
                out.examined_directories = 2;
            }
            (State::Directory, State::Absent) => {
                out.dirs_added = true;
            }
            (State::Absent, State::Directory) => {
                out.dirs_removed = true;
            }
            (State::Directory, t) if t.is_leaf() => {
                out.dirs_added = true;
                out.files_removed = true;
            }
            (o, State::Directory) if o.is_leaf() => {
                out.files_added = true;
                out.dirs_removed = true;
            }
            (o, State::Absent) if o.is_leaf() => {
                out.files_added = true;
            }
            (State::Absent, t) if t.is_leaf() => {
                out.files_removed = true;
            }
            (o, t) => {
                debug_assert!(o.is_leaf() && t.is_leaf());
                if o.leaf_stat_key() != t.leaf_stat_key() {
                    out.files_changed = true;
                }
            }
        }
        let has_diff = out.files_changed
            || out.files_added
            || out.files_removed
            || out.dirs_added
            || out.dirs_removed;
        out.exit_code = i32::from(has_diff);
        out
    }

    fn is_clean(&self) -> bool {
        self.exit_code == 0
    }
}

fn run_cli_json(original: &Path, target: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_diff-dirs"))
        .arg(original)
        .arg(target)
        .args(["--format", "json"])
        .output()
        .unwrap()
}

fn parse_jsonl(output: &Output) -> Vec<Value> {
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn opt_name(present: bool, name_json: &Value) -> Value {
    if present {
        Value::Array(vec![name_json.clone()])
    } else {
        Value::Array(Vec::new())
    }
}

#[cfg(unix)]
#[test]
fn oracle_81_paired_cases_match_cli_json_exhaustively() {
    let name = oracle_entry_name();
    let name_json = oracle_entry_json();

    // Sanity check: verify filesystem supports 1ns mtime resolution before testing.
    {
        let probe = Scratch::new("ns-probe");
        let a = probe.original.join("a");
        let b = probe.original.join("b");
        write_file(&a, b"x", 0o644, t0());
        write_file(&b, b"x", 0o644, t0_plus_1ns());
        assert_ne!(
            fs::symlink_metadata(&a).unwrap().modified().unwrap(),
            fs::symlink_metadata(&b).unwrap().modified().unwrap(),
            "scratch filesystem must preserve 1ns mtime precision"
        );
    }

    let mut checked = 0usize;
    let mut clean_count = 0usize;
    let mut diff_count = 0usize;

    for orig in State::ALL {
        for target in State::ALL {
            let s = Scratch::new("case");
            orig.materialize(&s.original, &name);
            target.materialize(&s.target, &name);

            let expected = ExpectedOutcome::compute(orig, target);
            let output = run_cli_json(&s.original, &s.target);
            assert!(
                output.stderr.is_empty(),
                "pair ({orig:?}, {target:?}) emitted unexpected stderr: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                output.status.code(),
                Some(expected.exit_code),
                "pair ({orig:?}, {target:?}) exit code mismatch"
            );

            let lines = parse_jsonl(&output);
            let summary = if expected.is_clean() {
                clean_count += 1;
                assert_eq!(
                    lines.len(),
                    1,
                    "clean pair ({orig:?}, {target:?}) must emit summary only"
                );
                &lines[0]
            } else {
                diff_count += 1;
                assert_eq!(
                    lines.len(),
                    2,
                    "divergent pair ({orig:?}, {target:?}) must emit 1 diff + 1 summary"
                );
                let diff = &lines[0];
                assert_eq!(diff["type"], "diff", "({orig:?}, {target:?})");
                assert_eq!(diff["dir"], "", "({orig:?}, {target:?})");
                assert_eq!(
                    diff["files"]["changed"],
                    opt_name(expected.files_changed, &name_json),
                    "({orig:?}, {target:?})"
                );
                assert_eq!(
                    diff["files"]["added"],
                    opt_name(expected.files_added, &name_json),
                    "({orig:?}, {target:?})"
                );
                assert_eq!(
                    diff["files"]["removed"],
                    opt_name(expected.files_removed, &name_json),
                    "({orig:?}, {target:?})"
                );
                assert_eq!(
                    diff["dirs"]["added"],
                    opt_name(expected.dirs_added, &name_json),
                    "({orig:?}, {target:?})"
                );
                assert_eq!(
                    diff["dirs"]["removed"],
                    opt_name(expected.dirs_removed, &name_json),
                    "({orig:?}, {target:?})"
                );
                &lines[1]
            };

            assert_eq!(summary["type"], "summary", "({orig:?}, {target:?})");
            assert_eq!(summary["state"], "complete", "({orig:?}, {target:?})");
            assert_eq!(summary["complete"], true, "({orig:?}, {target:?})");
            assert_eq!(
                summary["clean"],
                expected.is_clean(),
                "({orig:?}, {target:?})"
            );
            assert_eq!(
                summary["examined_directories"], expected.examined_directories,
                "({orig:?}, {target:?})"
            );
            assert_eq!(
                summary["counts"],
                json!({
                    "files": {
                        "changed": u64::from(expected.files_changed),
                        "added": u64::from(expected.files_added),
                        "removed": u64::from(expected.files_removed),
                    },
                    "dirs": {
                        "added": u64::from(expected.dirs_added),
                        "removed": u64::from(expected.dirs_removed),
                    },
                }),
                "({orig:?}, {target:?})"
            );
            let expected_roots = if expected.is_clean() {
                json!([])
            } else {
                json!([""])
            };
            assert_eq!(
                summary["topmost_divergent"], expected_roots,
                "({orig:?}, {target:?})"
            );
            assert_eq!(
                summary["changed_dirs"], expected_roots,
                "({orig:?}, {target:?})"
            );
            assert_eq!(summary["pruned"], json!([]), "({orig:?}, {target:?})");

            checked += 1;
        }
    }

    // 9x9 = 81 total cases.
    // Clean cases:
    // - 9 diagonal pairs
    // - 6 off-diagonal pairs among {FileBase, FileModeOnly, FileBytesSameStat} (3*2)
    // Total clean = 15; total divergent = 66.
    assert_eq!(checked, 81);
    assert_eq!(clean_count, 15);
    assert_eq!(diff_count, 66);
}

#[cfg(unix)]
#[test]
fn only_paired_directories_descend_and_expose_differing_child() {
    let name = oracle_entry_name();
    let name_json = oracle_entry_json();

    // 1. Paired directory with differing child MUST descend (`examined_directories == 2`)
    //    and emit a diff record at `dir = x\xff` exposing the child.
    {
        let s = Scratch::new("paired-dir-child");
        let orig_dir = s.original.join(&name);
        let target_dir = s.target.join(&name);
        fs::create_dir(&orig_dir).unwrap();
        fs::create_dir(&target_dir).unwrap();
        write_file(&orig_dir.join("child"), b"orig-child", 0o644, t0());
        write_file(
            &target_dir.join("child"),
            b"target-child-longer",
            0o644,
            t0(),
        );

        let output = run_cli_json(&s.original, &s.target);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        let lines = parse_jsonl(&output);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["type"], "diff");
        assert_eq!(lines[0]["dir"], name_json);
        assert_eq!(lines[0]["files"]["changed"], json!(["child"]));
        assert_eq!(lines[1]["type"], "summary");
        assert_eq!(lines[1]["complete"], true);
        assert_eq!(lines[1]["clean"], false);
        assert_eq!(lines[1]["examined_directories"], 2);
        assert_eq!(lines[1]["counts"]["files"]["changed"], 1);
        assert_eq!(lines[1]["topmost_divergent"], json!([name_json]));
        // `changed_dirs` records every both-sided directory whose subtree contains a difference,
        // including the root `""`, in depth-first post-order.
        assert_eq!(lines[1]["changed_dirs"], json!([name_json, ""]));
    }

    // 2. Non-paired directory transitions (Dir vs any non-Dir, in both directions)
    //    MUST NOT descend (`examined_directories == 1`) and MUST NEVER expose `child`.
    for other in State::ALL.into_iter().filter(|s| *s != State::Directory) {
        for dir_on_orig in [true, false] {
            let s = Scratch::new("unpaired-dir-child");
            if dir_on_orig {
                State::Directory.materialize(&s.original, &name);
                other.materialize(&s.target, &name);
            } else {
                other.materialize(&s.original, &name);
                State::Directory.materialize(&s.target, &name);
            }
            let output = run_cli_json(&s.original, &s.target);
            assert_eq!(output.status.code(), Some(1));
            let stdout = String::from_utf8(output.stdout.clone()).unwrap();
            assert!(
                !stdout.contains("child"),
                "unpaired dir transition must never expose child: {stdout}"
            );
            let lines = parse_jsonl(&output);
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[1]["examined_directories"], 1);
        }
    }
}
