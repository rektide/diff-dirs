//! Executable multi-receiver release cohort (`diffdir-tree-evidence-cohort`).
//!
//! Exercises the 1.0 multi-receiver release scenario from
//! `design/roadmap/multi-tree-v1-0.gpt63a.md`:
//! - One donor with shared payload (`pkg/changed.txt`, `pkg/same.txt`,
//!   `pkg/link -> rel//target`, `pkg/sub/deep.txt`, `pkg/extra_only_for_c.txt`,
//!   and out-of-scope `untouched/donor_only.txt`).
//! - Three receivers (A, B, C) with distinct starting states and per-receiver policies:
//!   - A: older `pkg/changed.txt`, unselected local sibling `pkg/local_keep.txt`,
//!     matching `pkg/same.txt`.
//!   - B: lacks `pkg/sub/` entirely, has obsolete leaf `pkg/obsolete.txt`,
//!     matching `pkg/same.txt`.
//!   - C: excludes `pkg/extra_only_for_c.txt`; in failure runs has an obstructed
//!     `RouteOnly` prefix or a refused collapse.
//! - Independent expected-tree verifier (names, bytes, literal symlink text, Unix
//!   modes, file mtimes, receiver inode isolation, donor immutability, zero leaked
//!   staging artifacts).
//! - Single-receiver parity, reversed lane orders `(A,B)/(B,A)` & `(A,B,C)/(C,B,A)`,
//!   clean zero-write repeats, `ContinueOtherLanes` vs `SoftFailFast`, shared donor
//!   failure, post-publication wrapper cleanup failure, 1x shared donor read counts
//!   vs N independent walks, and sequential vs borrowed Rayon pool parity.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use diff_dirs_transfer_sync::{
    CopyPolicy, EffectError, EffectErrorKind, EffectPolicy, FailPolicy, FailureDisposition,
    FailureSide, MirrorEffectPolicy, Progress, PublicationPolicy, ScopeOptions, SelectionBuilder,
    StreamFaults, StreamLaneSpec, SyncStream, SyncStreamConfig,
};
use diff_dirs_tree_compare::{LaneOutcome, WalkerConfig};
use diff_dirs_tree_inspect::Execution;
use diff_dirs_tree_inspect::observation::{
    DeclaredDirectory, DirectoryInput, EarlyHints, EntryView, FocusedEntry, NameAdmission,
    ObservationCountersSnapshot, ObservationPolicy, ObserveAll, PolicyError, RootAdmission,
    RootBinding, ShapeDecision, ShapeInput, SidePresence,
};

// Deterministic timestamps (nanosecond precision) for independent expected-tree checks.
fn ts(secs: u64, nanos: u32) -> SystemTime {
    UNIX_EPOCH + Duration::new(secs, nanos)
}
fn t_same() -> SystemTime {
    ts(1_700_000_100, 111_222_333)
}
fn t_donor_new() -> SystemTime {
    ts(1_700_000_200, 444_555_666)
}
fn t_old_a() -> SystemTime {
    ts(1_700_000_050, 100_200_300)
}
fn t_old_c() -> SystemTime {
    ts(1_700_000_060, 200_300_400)
}
fn t_deep() -> SystemTime {
    ts(1_700_000_300, 777_888_999)
}
fn t_extra() -> SystemTime {
    ts(1_700_000_400, 123_000_456)
}
fn t_local_a() -> SystemTime {
    ts(1_700_000_010, 999_000_111)
}
fn t_obsolete_b() -> SystemTime {
    ts(1_700_000_020, 555_000_222)
}
fn t_untouched() -> SystemTime {
    ts(1_700_000_030, 333_000_777)
}

const DONOR_CHANGED_BYTES: &[u8] = b"donor-changed-v2-payload";
const SHARED_SAME_BYTES: &[u8] = b"shared-same-content";
const DEEP_BYTES: &[u8] = b"deep-subtree-payload";
const EXTRA_BYTES: &[u8] = b"extra-payload-excluded-on-c";
const LOCAL_KEEP_A_BYTES: &[u8] = b"a-local-unselected-sibling";
const OLD_A_BYTES: &[u8] = b"receiver-a-older-v1";
const OLD_C_BYTES: &[u8] = b"receiver-c-older";
const OBSOLETE_B_BYTES: &[u8] = b"b-obsolete-leaf-to-remove";
const UNTOUCHED_BYTES: &[u8] = b"untouched-donor-only-payload";
const LITERAL_SYMLINK_TARGET: &str = "rel//target";

struct Scratch {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/cohort-release");
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix(&format!("{tag}-"))
            .tempdir_in(fs::canonicalize(&base).unwrap())
            .unwrap();
        let root = dir.path().to_path_buf();
        #[cfg(unix)]
        set_mode(&root, 0o755);
        Self { _dir: dir, root }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
}

#[cfg(unix)]
fn set_mode(path: impl AsRef<Path>, mode: u32) {
    fs::set_permissions(path.as_ref(), fs::Permissions::from_mode(mode)).unwrap();
}

fn write_regular(path: impl AsRef<Path>, bytes: &[u8], mode: u32, mtime: SystemTime) {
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
    #[cfg(unix)]
    set_mode(p, mode);
    #[cfg(not(unix))]
    let _ = mode;
}

fn create_dir_with_mode(path: impl AsRef<Path>, mode: u32) {
    let p = path.as_ref();
    fs::create_dir_all(p).unwrap();
    #[cfg(unix)]
    set_mode(p, mode);
    #[cfg(not(unix))]
    let _ = mode;
}

fn create_symlink_or_marker(link_path: impl AsRef<Path>, target: &str) {
    let p = link_path.as_ref();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    #[cfg(unix)]
    symlink(target, p).unwrap();
    #[cfg(not(unix))]
    write_regular(p, target.as_bytes(), 0o644, t_donor_new());
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum EntrySnapshot {
    Dir {
        #[cfg(unix)]
        mode: u32,
    },
    File {
        bytes: Vec<u8>,
        #[cfg(unix)]
        mode: u32,
        mtime: SystemTime,
    },
    Symlink {
        target: OsString,
    },
}

/// Independent filesystem tree snapshot comparing names, exact bytes, literal
/// symlink spellings, Unix modes, and regular-file mtimes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeSnapshot {
    entries: BTreeMap<PathBuf, EntrySnapshot>,
}

impl TreeSnapshot {
    fn capture(root: &Path) -> Self {
        let mut entries = BTreeMap::new();
        fn walk(root: &Path, dir: &Path, entries: &mut BTreeMap<PathBuf, EntrySnapshot>) {
            let mut children: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
            children.sort_by_key(|e| e.file_name());
            for child in children {
                let path = child.path();
                let rel = path.strip_prefix(root).unwrap().to_path_buf();
                let meta = fs::symlink_metadata(&path).unwrap();
                let ft = meta.file_type();
                if ft.is_symlink() {
                    entries.insert(
                        rel,
                        EntrySnapshot::Symlink {
                            target: fs::read_link(&path).unwrap().into_os_string(),
                        },
                    );
                } else if ft.is_dir() {
                    entries.insert(
                        rel,
                        EntrySnapshot::Dir {
                            #[cfg(unix)]
                            mode: meta.mode() & 0o7777,
                        },
                    );
                    walk(root, &path, entries);
                } else if ft.is_file() {
                    entries.insert(
                        rel,
                        EntrySnapshot::File {
                            bytes: fs::read(&path).unwrap(),
                            #[cfg(unix)]
                            mode: meta.mode() & 0o7777,
                            mtime: meta.modified().unwrap(),
                        },
                    );
                } else {
                    panic!("unexpected special entry at {path:?}");
                }
            }
        }
        walk(root, root, &mut entries);
        Self { entries }
    }
}

/// Strict donor snapshot including directory mtimes and Unix `(dev, ino)` to
/// verify complete donor immutability across syncs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DonorImmutabilitySnapshot {
    tree: TreeSnapshot,
    dir_mtimes: BTreeMap<PathBuf, SystemTime>,
    #[cfg(unix)]
    inodes: BTreeMap<PathBuf, (u64, u64)>,
}

impl DonorImmutabilitySnapshot {
    fn capture(root: &Path) -> Self {
        let tree = TreeSnapshot::capture(root);
        let mut dir_mtimes = BTreeMap::new();
        #[cfg(unix)]
        let mut inodes = BTreeMap::new();
        fn walk(
            root: &Path,
            dir: &Path,
            dir_mtimes: &mut BTreeMap<PathBuf, SystemTime>,
            #[cfg(unix)] inodes: &mut BTreeMap<PathBuf, (u64, u64)>,
        ) {
            let meta = fs::symlink_metadata(dir).unwrap();
            let rel = dir.strip_prefix(root).unwrap().to_path_buf();
            dir_mtimes.insert(rel.clone(), meta.modified().unwrap());
            #[cfg(unix)]
            inodes.insert(rel, (meta.dev(), meta.ino()));
            for entry in fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let emeta = fs::symlink_metadata(&path).unwrap();
                let erel = path.strip_prefix(root).unwrap().to_path_buf();
                #[cfg(unix)]
                inodes.insert(erel.clone(), (emeta.dev(), emeta.ino()));
                if emeta.file_type().is_dir() {
                    walk(
                        root,
                        &path,
                        dir_mtimes,
                        #[cfg(unix)]
                        inodes,
                    );
                }
            }
        }
        walk(
            root,
            root,
            &mut dir_mtimes,
            #[cfg(unix)]
            &mut inodes,
        );
        Self {
            tree,
            dir_mtimes,
            #[cfg(unix)]
            inodes,
        }
    }
}

fn assert_no_stage_artifacts(dir: &Path) {
    if !dir.exists() {
        return;
    }
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        assert!(
            !name.as_encoded_bytes().starts_with(b".diff-dirs-"),
            "leaked staging artifact at {:?}",
            entry.path()
        );
        if entry.file_type().unwrap().is_dir() {
            assert_no_stage_artifacts(&entry.path());
        }
    }
}

/// Verifies every regular file across all receivers has `nlink == 1` and its
/// `(dev, ino)` is disjoint from the donor and from every sibling receiver.
#[cfg(unix)]
fn assert_receiver_inode_isolation(donor: &Path, receivers: &[&Path]) {
    fn collect_file_inodes(root: &Path, check_nlink: bool) -> BTreeSet<(u64, u64)> {
        let mut out = BTreeSet::new();
        fn walk(dir: &Path, check_nlink: bool, out: &mut BTreeSet<(u64, u64)>) {
            for entry in fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let meta = fs::symlink_metadata(&path).unwrap();
                if meta.file_type().is_dir() {
                    walk(&path, check_nlink, out);
                } else if meta.file_type().is_file() {
                    if check_nlink {
                        assert_eq!(
                            meta.nlink(),
                            1,
                            "receiver file must be private (nlink == 1): {path:?}"
                        );
                    }
                    let inserted = out.insert((meta.dev(), meta.ino()));
                    assert!(
                        inserted,
                        "duplicate hardlinked file inode inside tree: {path:?}"
                    );
                }
            }
        }
        walk(root, check_nlink, &mut out);
        out
    }

    let donor_inodes = collect_file_inodes(donor, false);
    let mut seen_across_receivers = BTreeSet::new();
    for receiver in receivers {
        let recv_inodes = collect_file_inodes(receiver, true);
        for id in &recv_inodes {
            assert!(
                !donor_inodes.contains(id),
                "receiver {receiver:?} shares inode {id:?} with donor"
            );
            assert!(
                seen_across_receivers.insert(*id),
                "receiver {receiver:?} shares inode {id:?} with another receiver"
            );
        }
    }
}

#[cfg(not(unix))]
fn assert_receiver_inode_isolation(_donor: &Path, _receivers: &[&Path]) {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ReceiverId {
    A,
    B,
    C,
}

impl ReceiverId {
    fn dir_name(self) -> &'static str {
        match self {
            Self::A => "target_a",
            Self::B => "target_b",
            Self::C => "target_c",
        }
    }
}

/// Independently constructed expected final tree for each healthy receiver,
/// computed strictly from specification (never by running `SyncStream`).
fn expected_tree_for(id: ReceiverId, include_a_local_keep: bool) -> TreeSnapshot {
    let mut entries = BTreeMap::new();
    entries.insert(
        PathBuf::from("pkg"),
        EntrySnapshot::Dir {
            #[cfg(unix)]
            mode: 0o755,
        },
    );
    entries.insert(
        PathBuf::from("pkg/sub"),
        EntrySnapshot::Dir {
            #[cfg(unix)]
            mode: 0o750,
        },
    );
    entries.insert(
        PathBuf::from("pkg/changed.txt"),
        EntrySnapshot::File {
            bytes: DONOR_CHANGED_BYTES.to_vec(),
            #[cfg(unix)]
            mode: 0o644,
            mtime: t_donor_new(),
        },
    );
    entries.insert(
        PathBuf::from("pkg/same.txt"),
        EntrySnapshot::File {
            bytes: SHARED_SAME_BYTES.to_vec(),
            #[cfg(unix)]
            mode: 0o755,
            mtime: t_same(),
        },
    );
    #[cfg(unix)]
    entries.insert(
        PathBuf::from("pkg/link"),
        EntrySnapshot::Symlink {
            target: OsString::from(LITERAL_SYMLINK_TARGET),
        },
    );
    #[cfg(not(unix))]
    entries.insert(
        PathBuf::from("pkg/link"),
        EntrySnapshot::File {
            bytes: LITERAL_SYMLINK_TARGET.as_bytes().to_vec(),
            mtime: t_donor_new(),
        },
    );
    entries.insert(
        PathBuf::from("pkg/sub/deep.txt"),
        EntrySnapshot::File {
            bytes: DEEP_BYTES.to_vec(),
            #[cfg(unix)]
            mode: 0o640,
            mtime: t_deep(),
        },
    );
    if id != ReceiverId::C {
        entries.insert(
            PathBuf::from("pkg/extra_only_for_c.txt"),
            EntrySnapshot::File {
                bytes: EXTRA_BYTES.to_vec(),
                #[cfg(unix)]
                mode: 0o644,
                mtime: t_extra(),
            },
        );
    }
    if id == ReceiverId::A && include_a_local_keep {
        entries.insert(
            PathBuf::from("pkg/local_keep.txt"),
            EntrySnapshot::File {
                bytes: LOCAL_KEEP_A_BYTES.to_vec(),
                #[cfg(unix)]
                mode: 0o600,
                mtime: t_local_a(),
            },
        );
    }
    TreeSnapshot { entries }
}

/// Populates the shared donor payload.
fn populate_donor(donor: &Path) {
    create_dir_with_mode(donor, 0o755);
    create_dir_with_mode(donor.join("pkg"), 0o755);
    write_regular(
        donor.join("pkg/changed.txt"),
        DONOR_CHANGED_BYTES,
        0o644,
        t_donor_new(),
    );
    write_regular(
        donor.join("pkg/same.txt"),
        SHARED_SAME_BYTES,
        0o755,
        t_same(),
    );
    create_symlink_or_marker(donor.join("pkg/link"), LITERAL_SYMLINK_TARGET);
    create_dir_with_mode(donor.join("pkg/sub"), 0o750);
    write_regular(donor.join("pkg/sub/deep.txt"), DEEP_BYTES, 0o640, t_deep());
    write_regular(
        donor.join("pkg/extra_only_for_c.txt"),
        EXTRA_BYTES,
        0o644,
        t_extra(),
    );
    create_dir_with_mode(donor.join("untouched"), 0o755);
    write_regular(
        donor.join("untouched/donor_only.txt"),
        UNTOUCHED_BYTES,
        0o644,
        t_untouched(),
    );
}

/// Populates each receiver's distinct starting state.
fn populate_receiver(root: &Path, id: ReceiverId) {
    create_dir_with_mode(root, 0o755);
    create_dir_with_mode(root.join("pkg"), 0o755);
    match id {
        ReceiverId::A => {
            write_regular(root.join("pkg/changed.txt"), OLD_A_BYTES, 0o644, t_old_a());
            write_regular(
                root.join("pkg/local_keep.txt"),
                LOCAL_KEEP_A_BYTES,
                0o600,
                t_local_a(),
            );
            write_regular(
                root.join("pkg/same.txt"),
                SHARED_SAME_BYTES,
                0o755,
                t_same(),
            );
        }
        ReceiverId::B => {
            write_regular(
                root.join("pkg/obsolete.txt"),
                OBSOLETE_B_BYTES,
                0o644,
                t_obsolete_b(),
            );
            write_regular(
                root.join("pkg/same.txt"),
                SHARED_SAME_BYTES,
                0o755,
                t_same(),
            );
        }
        ReceiverId::C => {
            write_regular(root.join("pkg/changed.txt"), OLD_C_BYTES, 0o644, t_old_c());
            write_regular(
                root.join("pkg/same.txt"),
                SHARED_SAME_BYTES,
                0o755,
                t_same(),
            );
        }
    }
}

/// Per-receiver observation policy scoped to `pkg/`:
/// - Prunes `untouched/` (and anything other than `pkg`) at root for every lane.
/// - Receiver A preserves `pkg/local_keep.txt`.
/// - Receiver C excludes `pkg/extra_only_for_c.txt`.
struct CohortObsPolicy {
    receivers: Vec<ReceiverId>,
}

impl CohortObsPolicy {
    fn new(receivers: &[ReceiverId]) -> Self {
        Self {
            receivers: receivers.to_vec(),
        }
    }
}

impl ObservationPolicy for CohortObsPolicy {
    type Context = ReceiverId;

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<ReceiverId>, PolicyError> {
        let id = self.receivers[root.lane];
        match ObserveAll::including_one_sided().bind_root(root)? {
            RootAdmission::Enter { sides, .. } => Ok(RootAdmission::Enter { context: id, sides }),
            RootAdmission::Prune => Ok(RootAdmission::Prune),
        }
    }

    fn names(
        &self,
        ctx: &ReceiverId,
        parent: &Path,
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        if parent.as_os_str().is_empty() {
            return if name == "pkg" {
                NameAdmission::Observe
            } else {
                NameAdmission::Prune
            };
        }
        if parent == Path::new("pkg") {
            match (*ctx, name.to_str()) {
                (ReceiverId::A, Some("local_keep.txt")) => return NameAdmission::Prune,
                (ReceiverId::C, Some("extra_only_for_c.txt")) => return NameAdmission::Prune,
                _ => {}
            }
        }
        NameAdmission::Observe
    }

    fn shape(
        &self,
        ctx: &ReceiverId,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<ReceiverId>, PolicyError> {
        let decision = ObserveAll::including_one_sided().shape(&(), input)?;
        Ok(ShapeDecision {
            assessment: decision.assessment,
            demands: decision.demands,
            default_descent: decision.default_descent.map(|d| {
                diff_dirs_tree_inspect::observation::ChildDescent {
                    sides: d.sides,
                    context: *ctx,
                }
            }),
        })
    }
}

fn route_only_pkg_manifest() -> DirectoryInput {
    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("pkg", true, true)]),
    );
    manifest.insert(PathBuf::from("pkg"), DeclaredDirectory::PhysicalSubtree);
    DirectoryInput::manifest(manifest)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReceiverRunResult {
    tree: TreeSnapshot,
    progress: Progress,
    planned: u64,
    visible_completed: usize,
    satisfied: bool,
}

fn run_cohort(
    tag: &str,
    order: &[ReceiverId],
    execution: Execution,
    #[cfg(feature = "parallel")] pool: Option<&rayon::ThreadPool>,
) -> BTreeMap<ReceiverId, ReceiverRunResult> {
    let s = Scratch::new(tag);
    let donor = s.path("donor");
    populate_donor(&donor);
    let donor_before = DonorImmutabilitySnapshot::capture(&donor);

    let mut roots = BTreeMap::new();
    #[cfg(unix)]
    let mut pre_same_inodes = BTreeMap::new();
    for &id in order {
        let target = s.path(id.dir_name());
        populate_receiver(&target, id);
        #[cfg(unix)]
        {
            let meta = fs::symlink_metadata(target.join("pkg/same.txt")).unwrap();
            pre_same_inodes.insert(id, (meta.dev(), meta.ino()));
        }
        roots.insert(id, target);
    }

    let lanes: Vec<_> = order
        .iter()
        .map(|id| {
            StreamLaneSpec::writer(
                &roots[id],
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    ..ScopeOptions::default()
                },
            )
        })
        .collect();

    let cfg = SyncStreamConfig {
        walker: WalkerConfig {
            execution,
            ..WalkerConfig::default()
        },
        fail_policy: FailPolicy::ContinueOtherLanes,
        ..SyncStreamConfig::default()
    };

    let stream = SyncStream::bind(
        CohortObsPolicy::new(order),
        MirrorEffectPolicy::default(),
        &donor,
        lanes,
        cfg,
    )
    .unwrap();

    #[cfg(feature = "parallel")]
    let report = match pool {
        Some(p) => p.install(|| stream.run_to_completion_in_pool(p)).unwrap(),
        None => stream.run_to_completion().unwrap(),
    };
    #[cfg(not(feature = "parallel"))]
    let report = stream.run_to_completion().unwrap();

    assert_eq!(
        DonorImmutabilitySnapshot::capture(&donor),
        donor_before,
        "donor MUST remain completely immutable ({tag})"
    );

    let root_refs: Vec<&Path> = order.iter().map(|id| roots[id].as_path()).collect();
    assert_receiver_inode_isolation(&donor, &root_refs);

    let mut out = BTreeMap::new();
    for (idx, &id) in order.iter().enumerate() {
        let lane = &report.lanes[idx];
        assert_eq!(
            lane.outcome,
            LaneOutcome::Completed,
            "lane {id:?} failed in {tag}: {:?}",
            lane.outcome
        );
        assert!(
            lane.accounting.policy.satisfied,
            "lane {id:?} policy must be satisfied in {tag}"
        );
        assert_no_stage_artifacts(&roots[&id]);

        // Unchanged `pkg/same.txt` must keep its original inode (zero rewrite).
        #[cfg(unix)]
        {
            let meta = fs::symlink_metadata(roots[&id].join("pkg/same.txt")).unwrap();
            assert_eq!(
                (meta.dev(), meta.ino()),
                pre_same_inodes[&id],
                "equal pkg/same.txt must not be rewritten on {id:?} ({tag})"
            );
        }

        let tree = TreeSnapshot::capture(&roots[&id]);
        assert_eq!(
            tree,
            expected_tree_for(id, true),
            "receiver {id:?} tree diverges from independent expected tree ({tag})"
        );

        out.insert(
            id,
            ReceiverRunResult {
                tree,
                progress: lane.accounting.progress.clone(),
                planned: lane.accounting.planned,
                visible_completed: lane.accounting.visible_completed,
                satisfied: lane.accounting.policy.satisfied,
            },
        );
    }
    out
}

/// Single-receiver parity, independent expected tree, reversed lane
/// orders `(A, B)` / `(B, A)` and `(A, B, C)` / `(C, B, A)`, inode isolation,
/// and donor immutability.
#[test]
fn cohort_matches_independent_expected_tree_and_single_receiver_parity_across_lane_orders() {
    let single_a = run_cohort(
        "single-a",
        &[ReceiverId::A],
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );
    let single_b = run_cohort(
        "single-b",
        &[ReceiverId::B],
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );
    let single_c = run_cohort(
        "single-c",
        &[ReceiverId::C],
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );

    let ab = run_cohort(
        "pair-ab",
        &[ReceiverId::A, ReceiverId::B],
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );
    let ba = run_cohort(
        "pair-ba",
        &[ReceiverId::B, ReceiverId::A],
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );

    let abc = run_cohort(
        "triple-abc",
        &[ReceiverId::A, ReceiverId::B, ReceiverId::C],
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );
    let cba = run_cohort(
        "triple-cba",
        &[ReceiverId::C, ReceiverId::B, ReceiverId::A],
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );

    // Every receiver in every permutation matches its fresh single-receiver run
    // identically (tree, progress, planned count, visible_completed, satisfaction).
    assert_eq!(ab[&ReceiverId::A], single_a[&ReceiverId::A]);
    assert_eq!(ba[&ReceiverId::A], single_a[&ReceiverId::A]);
    assert_eq!(abc[&ReceiverId::A], single_a[&ReceiverId::A]);
    assert_eq!(cba[&ReceiverId::A], single_a[&ReceiverId::A]);

    assert_eq!(ab[&ReceiverId::B], single_b[&ReceiverId::B]);
    assert_eq!(ba[&ReceiverId::B], single_b[&ReceiverId::B]);
    assert_eq!(abc[&ReceiverId::B], single_b[&ReceiverId::B]);
    assert_eq!(cba[&ReceiverId::B], single_b[&ReceiverId::B]);

    assert_eq!(abc[&ReceiverId::C], single_c[&ReceiverId::C]);
    assert_eq!(cba[&ReceiverId::C], single_c[&ReceiverId::C]);

    // Sanity-check distinct work shapes per receiver:
    // - A copied changed.txt, extra_only_for_c.txt, sub/deep.txt (3 files), created sub (1 dir), removed 0 files.
    assert_eq!(abc[&ReceiverId::A].progress.files_copied, 3);
    assert_eq!(abc[&ReceiverId::A].progress.directories_created, 1);
    assert_eq!(abc[&ReceiverId::A].progress.files_removed, 0);
    // - B copied changed.txt, extra_only_for_c.txt, sub/deep.txt (3 files), created sub (1 dir), removed obsolete.txt (1 file).
    assert_eq!(abc[&ReceiverId::B].progress.files_copied, 3);
    assert_eq!(abc[&ReceiverId::B].progress.directories_created, 1);
    assert_eq!(abc[&ReceiverId::B].progress.files_removed, 1);
    // - C copied changed.txt, sub/deep.txt (2 files — excluded extra_only_for_c.txt), created sub (1 dir), removed 0 files.
    assert_eq!(abc[&ReceiverId::C].progress.files_copied, 2);
    assert_eq!(abc[&ReceiverId::C].progress.directories_created, 1);
    assert_eq!(abc[&ReceiverId::C].progress.files_removed, 0);
}

/// Clean repeat on the settled cohort performs ZERO payload writes.
#[test]
fn cohort_clean_repeat_performs_zero_payload_writes() {
    let s = Scratch::new("clean-repeat");
    let donor = s.path("donor");
    populate_donor(&donor);
    let order = [ReceiverId::A, ReceiverId::B, ReceiverId::C];
    let roots: Vec<PathBuf> = order
        .iter()
        .map(|&id| {
            let p = s.path(id.dir_name());
            populate_receiver(&p, id);
            p
        })
        .collect();

    let run_once = || {
        let lanes: Vec<_> = roots
            .iter()
            .map(|p| {
                StreamLaneSpec::writer(
                    p,
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        ..ScopeOptions::default()
                    },
                )
            })
            .collect();
        SyncStream::bind(
            CohortObsPolicy::new(&order),
            MirrorEffectPolicy::default(),
            &donor,
            lanes,
            SyncStreamConfig::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap()
    };

    let first = run_once();
    for (idx, id) in order.iter().enumerate() {
        assert_eq!(first.lanes[idx].outcome, LaneOutcome::Completed, "{id:?}");
        assert_eq!(
            TreeSnapshot::capture(&roots[idx]),
            expected_tree_for(*id, true)
        );
    }

    let settled_donor = DonorImmutabilitySnapshot::capture(&donor);
    let settled_receivers: Vec<_> = roots
        .iter()
        .map(|p| DonorImmutabilitySnapshot::capture(p))
        .collect();

    let repeat = run_once();
    for (idx, id) in order.iter().enumerate() {
        let lane = &repeat.lanes[idx];
        assert_eq!(lane.outcome, LaneOutcome::Completed, "repeat lane {id:?}");
        assert!(
            lane.accounting.policy.satisfied,
            "repeat lane {id:?} satisfied"
        );
        assert_eq!(lane.accounting.progress.files_copied, 0, "{id:?}");
        assert_eq!(lane.accounting.progress.files_reflinked, 0, "{id:?}");
        assert_eq!(lane.accounting.progress.symlinks_created, 0, "{id:?}");
        assert_eq!(lane.accounting.progress.directories_created, 0, "{id:?}");
        assert_eq!(lane.accounting.progress.files_removed, 0, "{id:?}");
        assert_eq!(lane.accounting.progress.symlinks_removed, 0, "{id:?}");
        assert_eq!(lane.accounting.progress.directories_removed, 0, "{id:?}");
        assert_eq!(lane.accounting.planned, 0, "{id:?}");
        assert_eq!(lane.accounting.visible_completed, 0, "{id:?}");
        assert_eq!(
            DonorImmutabilitySnapshot::capture(&roots[idx]),
            settled_receivers[idx],
            "clean repeat must not perturb settled receiver {id:?}"
        );
    }
    assert_eq!(DonorImmutabilitySnapshot::capture(&donor), settled_donor);
}

/// `FailPolicy::ContinueOtherLanes`: obstructed `RouteOnly` prefix on C
/// AND refused collapse on C NEVER poison A or B (checked in both `[A, B, C]`
/// and `[C, B, A]` orders).
#[test]
fn continue_independent_lanes_isolates_obstructed_receiver_c_from_a_and_b() {
    // Subcase 1: non-directory regular file obstructing `RouteOnly` prefix `pkg` on C.
    for (tag, order) in [
        (
            "continue-obstruct-abc",
            [ReceiverId::A, ReceiverId::B, ReceiverId::C],
        ),
        (
            "continue-obstruct-cba",
            [ReceiverId::C, ReceiverId::B, ReceiverId::A],
        ),
    ] {
        let s = Scratch::new(tag);
        let donor = s.path("donor");
        populate_donor(&donor);
        let donor_before = DonorImmutabilitySnapshot::capture(&donor);

        let mut roots = BTreeMap::new();
        for &id in &order {
            let p = s.path(id.dir_name());
            if id == ReceiverId::C {
                create_dir_with_mode(&p, 0o755);
                write_regular(p.join("pkg"), b"obstructing-non-dir-on-c", 0o644, t_old_c());
            } else {
                populate_receiver(&p, id);
            }
            roots.insert(id, p);
        }
        #[cfg(unix)]
        let c_obstruct_ino = {
            let meta = fs::symlink_metadata(roots[&ReceiverId::C].join("pkg")).unwrap();
            (meta.dev(), meta.ino())
        };

        let lanes: Vec<_> = order
            .iter()
            .map(|id| {
                StreamLaneSpec::writer(
                    &roots[id],
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        ..ScopeOptions::default()
                    },
                )
            })
            .collect();

        let report = SyncStream::bind(
            CohortObsPolicy::new(&order),
            MirrorEffectPolicy::default(),
            &donor,
            lanes,
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: route_only_pkg_manifest(),
                    ..WalkerConfig::default()
                },
                fail_policy: FailPolicy::ContinueOtherLanes,
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(DonorImmutabilitySnapshot::capture(&donor), donor_before);
        assert_receiver_inode_isolation(
            &donor,
            &[
                roots[&ReceiverId::A].as_path(),
                roots[&ReceiverId::B].as_path(),
            ],
        );

        for (idx, &id) in order.iter().enumerate() {
            let lane = &report.lanes[idx];
            assert_no_stage_artifacts(&roots[&id]);
            if id == ReceiverId::C {
                assert!(
                    matches!(lane.outcome, LaneOutcome::Failed { .. }),
                    "{tag}: C must fail"
                );
                let err = lane
                    .primary_effect_error
                    .as_ref()
                    .expect("C primary_effect_error");
                assert_eq!(err.kind, EffectErrorKind::Refused, "{tag}");
                assert_eq!(err.side, FailureSide::Target, "{tag}");
                assert_eq!(err.disposition, FailureDisposition::PreRetirement, "{tag}");
                assert_eq!(lane.accounting.visible_completed, 0, "{tag}");
                assert_eq!(lane.accounting.progress, Progress::default(), "{tag}");

                let fail = lane
                    .project_failure_with_roots(&donor, &roots[&id])
                    .expect("projected Failure");
                let receipt = lane
                    .project_failure_receipt_with_roots(&donor, &roots[&id])
                    .expect("projected Receipt");
                assert_eq!(fail.side(), Some(FailureSide::Target), "{tag}");
                assert_eq!(
                    fail.disposition(),
                    Some(FailureDisposition::PreRetirement),
                    "{tag}"
                );
                assert_eq!(receipt.primary.side, Some(FailureSide::Target), "{tag}");
                assert_eq!(
                    receipt.primary.disposition,
                    Some(FailureDisposition::PreRetirement),
                    "{tag}"
                );
                assert_eq!(receipt.visible_completed, 0, "{tag}");

                // Obstructing file survives untouched.
                assert_eq!(
                    fs::read(roots[&id].join("pkg")).unwrap(),
                    b"obstructing-non-dir-on-c"
                );
                #[cfg(unix)]
                {
                    let meta = fs::symlink_metadata(roots[&id].join("pkg")).unwrap();
                    assert_eq!((meta.dev(), meta.ino()), c_obstruct_ino);
                }
            } else {
                assert_eq!(
                    lane.outcome,
                    LaneOutcome::Completed,
                    "{tag}: healthy {id:?} must complete"
                );
                assert!(
                    lane.accounting.policy.satisfied,
                    "{tag}: healthy {id:?} satisfied"
                );
                assert_eq!(
                    TreeSnapshot::capture(&roots[&id]),
                    expected_tree_for(id, true),
                    "{tag}: healthy {id:?} must match expected tree identically"
                );
            }
        }
    }

    // Subcase 2: refused collapse on C (C has directory `pkg/changed.txt/protected`
    // while donor has regular file `pkg/changed.txt`).
    struct RefuseProtectedCollapseOnC {
        inner: MirrorEffectPolicy,
    }

    impl EffectPolicy<ReceiverId> for RefuseProtectedCollapseOnC {
        fn select(
            &self,
            builder: &mut SelectionBuilder<'_, ReceiverId>,
        ) -> Result<(), EffectError> {
            self.inner.select(builder)
        }

        fn check_collapse_descendant(
            &self,
            lane: usize,
            ctx: &ReceiverId,
            logical_rel: &Path,
            entry: EntryView<'_>,
        ) -> Result<(), EffectError> {
            if *ctx == ReceiverId::C && entry.name == "protected" {
                return Err(EffectError::refused(
                    "collapse_guard",
                    logical_rel,
                    "receiver C protects descendant",
                ));
            }
            self.inner
                .check_collapse_descendant(lane, ctx, logical_rel, entry)
        }
    }

    let s = Scratch::new("continue-refused-collapse");
    let donor = s.path("donor");
    populate_donor(&donor);
    let order = [ReceiverId::A, ReceiverId::B, ReceiverId::C];
    let target_a = s.path("target_a");
    let target_b = s.path("target_b");
    let target_c = s.path("target_c");
    populate_receiver(&target_a, ReceiverId::A);
    populate_receiver(&target_b, ReceiverId::B);
    create_dir_with_mode(&target_c, 0o755);
    create_dir_with_mode(target_c.join("pkg"), 0o755);
    write_regular(
        target_c.join("pkg/changed.txt/protected"),
        b"c-protected-child",
        0o644,
        t_old_c(),
    );
    write_regular(
        target_c.join("pkg/same.txt"),
        SHARED_SAME_BYTES,
        0o755,
        t_same(),
    );

    let report = SyncStream::bind(
        CohortObsPolicy::new(&order),
        RefuseProtectedCollapseOnC {
            inner: MirrorEffectPolicy::default(),
        },
        &donor,
        vec![
            StreamLaneSpec::writer(
                &target_a,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    ..ScopeOptions::default()
                },
            ),
            StreamLaneSpec::writer(
                &target_b,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    ..ScopeOptions::default()
                },
            ),
            StreamLaneSpec::writer(
                &target_c,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    ..ScopeOptions::default()
                },
            ),
        ],
        SyncStreamConfig {
            fail_policy: FailPolicy::ContinueOtherLanes,
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    assert_eq!(report.lanes[0].outcome, LaneOutcome::Completed);
    assert_eq!(report.lanes[1].outcome, LaneOutcome::Completed);
    assert_eq!(
        TreeSnapshot::capture(&target_a),
        expected_tree_for(ReceiverId::A, true)
    );
    assert_eq!(
        TreeSnapshot::capture(&target_b),
        expected_tree_for(ReceiverId::B, true)
    );

    let c_lane = &report.lanes[2];
    assert!(matches!(c_lane.outcome, LaneOutcome::Failed { .. }));
    let c_receipt = c_lane
        .project_failure_receipt_with_roots(&donor, &target_c)
        .unwrap();
    assert_eq!(c_receipt.primary.side, Some(FailureSide::Target));
    assert_eq!(
        c_receipt.primary.disposition,
        Some(FailureDisposition::PreRetirement)
    );
    assert_eq!(
        fs::read(target_c.join("pkg/changed.txt/protected")).unwrap(),
        b"c-protected-child"
    );
}

/// `FailPolicy::SoftFailFast`: asserts the allowed committed prefix AND
/// explicit abandonment/failure accounting without falsely requiring order
/// independence.
#[test]
fn soft_fail_fast_records_allowed_committed_prefix_and_explicit_abandonment() {
    // Case 1: Obstruction at root `RouteOnly` prefix `pkg` on C in `[A, B, C]`.
    // Soft fail-fast triggers at root before descending into `pkg/`, so A and B
    // are explicitly abandoned with 0 payload writes and C reports Target/PreRetirement.
    {
        let s = Scratch::new("soft-ff-root-obstruct");
        let donor = s.path("donor");
        populate_donor(&donor);
        let donor_before = DonorImmutabilitySnapshot::capture(&donor);
        let order = [ReceiverId::A, ReceiverId::B, ReceiverId::C];
        let target_a = s.path("target_a");
        let target_b = s.path("target_b");
        let target_c = s.path("target_c");
        populate_receiver(&target_a, ReceiverId::A);
        populate_receiver(&target_b, ReceiverId::B);
        create_dir_with_mode(&target_c, 0o755);
        write_regular(target_c.join("pkg"), b"obstructing-c", 0o644, t_old_c());

        let report = SyncStream::bind(
            CohortObsPolicy::new(&order),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(
                    &target_a,
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        ..ScopeOptions::default()
                    },
                ),
                StreamLaneSpec::writer(
                    &target_b,
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        ..ScopeOptions::default()
                    },
                ),
                StreamLaneSpec::writer(
                    &target_c,
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        ..ScopeOptions::default()
                    },
                ),
            ],
            SyncStreamConfig {
                walker: WalkerConfig {
                    input: route_only_pkg_manifest(),
                    ..WalkerConfig::default()
                },
                fail_policy: FailPolicy::SoftFailFast,
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(DonorImmutabilitySnapshot::capture(&donor), donor_before);
        for (idx, id) in order.iter().enumerate() {
            let lane = &report.lanes[idx];
            assert!(
                matches!(lane.outcome, LaneOutcome::Failed { .. }),
                "SoftFailFast must terminate lane {id:?} as Failed, got {:?}",
                lane.outcome
            );
            assert!(
                !lane.accounting.policy.satisfied,
                "abandoned/failed lane {id:?} cannot be satisfied"
            );
            assert_eq!(lane.accounting.visible_completed, 0, "{id:?}");
        }
        let c_receipt = report.lanes[2]
            .project_failure_receipt_with_roots(&donor, &target_c)
            .unwrap();
        assert_eq!(c_receipt.primary.side, Some(FailureSide::Target));
        assert_eq!(
            c_receipt.primary.disposition,
            Some(FailureDisposition::PreRetirement)
        );
        assert_eq!(fs::read(target_c.join("pkg")).unwrap(), b"obstructing-c");
    }

    // Case 2: Deeper failure on C inside `pkg/sub/deep.txt` while A and B are
    // earlier peers in `[A, B, C]`. A and B have already committed their `pkg/`
    // sibling prefix (`visible_completed > 0`) before C fails in `pkg/sub`, then
    // SoftFailFast explicitly records the failure/abandonment without claiming
    // satisfaction for any unfinished lane and with zero leaked staging artifacts.
    {
        let s = Scratch::new("soft-ff-deep-prefix");
        let donor = s.path("donor");
        populate_donor(&donor);
        let donor_before = DonorImmutabilitySnapshot::capture(&donor);
        let order = [ReceiverId::A, ReceiverId::B, ReceiverId::C];
        let target_a = s.path("target_a");
        let target_b = s.path("target_b");
        let target_c = s.path("target_c");
        populate_receiver(&target_a, ReceiverId::A);
        populate_receiver(&target_b, ReceiverId::B);
        populate_receiver(&target_c, ReceiverId::C);

        let faults_c = StreamFaults::new();
        faults_c.inject_write_error("pkg/sub/deep.txt", "injected deep write error on C");

        let report = SyncStream::bind(
            CohortObsPolicy::new(&order),
            MirrorEffectPolicy::default(),
            &donor,
            vec![
                StreamLaneSpec::writer(
                    &target_a,
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        ..ScopeOptions::default()
                    },
                ),
                StreamLaneSpec::writer(
                    &target_b,
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        ..ScopeOptions::default()
                    },
                ),
                StreamLaneSpec::writer(
                    &target_c,
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        faults: faults_c,
                        ..ScopeOptions::default()
                    },
                ),
            ],
            SyncStreamConfig {
                fail_policy: FailPolicy::SoftFailFast,
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(DonorImmutabilitySnapshot::capture(&donor), donor_before);
        for p in [&target_a, &target_b, &target_c] {
            assert_no_stage_artifacts(p);
        }

        // C MUST fail on `pkg/sub/deep.txt` with honest prior prefix credit (e.g. `pkg/changed.txt`).
        let c_lane = &report.lanes[2];
        assert!(matches!(c_lane.outcome, LaneOutcome::Failed { .. }));
        assert!(!c_lane.accounting.policy.satisfied);
        let c_receipt = c_lane
            .project_failure_receipt_with_roots(&donor, &target_c)
            .unwrap();
        assert_eq!(c_receipt.primary.side, Some(FailureSide::Target));
        assert_eq!(
            c_receipt.primary.disposition,
            Some(FailureDisposition::PreRetirement)
        );
        assert_eq!(
            c_receipt.primary.relative,
            PathBuf::from("pkg/sub/deep.txt")
        );
        assert!(
            c_receipt.visible_completed >= 1,
            "C committed prefix before failing in pkg/sub"
        );

        // Peers A and B either finished their allowed committed prefix cleanly OR
        // were explicitly abandoned (`Failed`, `!policy.satisfied`) with honest
        // `visible_completed` matching disk state — never claiming `Completed` on
        // a partial tree.
        for (idx, (id, root)) in [(ReceiverId::A, &target_a), (ReceiverId::B, &target_b)]
            .into_iter()
            .enumerate()
        {
            let lane = &report.lanes[idx];
            match &lane.outcome {
                LaneOutcome::Completed => {
                    assert!(lane.accounting.policy.satisfied);
                    assert_eq!(TreeSnapshot::capture(root), expected_tree_for(id, true));
                }
                LaneOutcome::Failed {
                    visible_completed, ..
                } => {
                    assert!(!lane.accounting.policy.satisfied);
                    assert_eq!(*visible_completed, lane.accounting.visible_completed);
                    assert!(
                        *visible_completed > 0,
                        "{id:?} should retain credit for its committed pkg/ prefix"
                    );
                }
                other => panic!("unexpected terminal lane outcome for {id:?}: {other:?}"),
            }
        }
    }
}

/// Shared donor failure (`chmod 000 donor/pkg/changed.txt`): affects every
/// lane needing that donor file with `FailureSide::Donor` +
/// `FailureDisposition::PreRetirement`, preserving existing receiver files.
#[cfg(unix)]
#[test]
fn shared_donor_failure_reports_donor_pre_retirement_and_preserves_receivers() {
    let s = Scratch::new("shared-donor-failure");
    let donor = s.path("donor");
    populate_donor(&donor);
    let order = [ReceiverId::A, ReceiverId::B, ReceiverId::C];
    let target_a = s.path("target_a");
    let target_b = s.path("target_b");
    let target_c = s.path("target_c");
    populate_receiver(&target_a, ReceiverId::A);
    populate_receiver(&target_b, ReceiverId::B);
    populate_receiver(&target_c, ReceiverId::C);

    let a_old_ino = fs::symlink_metadata(target_a.join("pkg/changed.txt"))
        .unwrap()
        .ino();
    let c_old_ino = fs::symlink_metadata(target_c.join("pkg/changed.txt"))
        .unwrap()
        .ino();

    // Make shared donor file unreadable for all three lanes.
    set_mode(donor.join("pkg/changed.txt"), 0o000);

    let report = SyncStream::bind(
        CohortObsPolicy::new(&order),
        MirrorEffectPolicy::default(),
        &donor,
        vec![
            StreamLaneSpec::writer(
                &target_a,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    ..ScopeOptions::default()
                },
            ),
            StreamLaneSpec::writer(
                &target_b,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    ..ScopeOptions::default()
                },
            ),
            StreamLaneSpec::writer(
                &target_c,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    ..ScopeOptions::default()
                },
            ),
        ],
        SyncStreamConfig {
            fail_policy: FailPolicy::ContinueOtherLanes,
            ..SyncStreamConfig::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();

    // Restore donor permissions immediately so tempdir cleanup always succeeds.
    set_mode(donor.join("pkg/changed.txt"), 0o644);

    for (idx, (id, root)) in [
        (ReceiverId::A, &target_a),
        (ReceiverId::B, &target_b),
        (ReceiverId::C, &target_c),
    ]
    .into_iter()
    .enumerate()
    {
        let lane = &report.lanes[idx];
        assert!(
            matches!(lane.outcome, LaneOutcome::Failed { .. }),
            "{id:?} must fail on unreadable donor"
        );
        assert!(!lane.accounting.policy.satisfied, "{id:?}");
        assert_no_stage_artifacts(root);

        let fail = lane
            .project_failure_with_roots(&donor, root)
            .expect("projected Failure");
        let receipt = lane
            .project_failure_receipt_with_roots(&donor, root)
            .expect("projected Receipt");

        assert_eq!(fail.side(), Some(FailureSide::Donor), "{id:?}");
        assert_eq!(
            fail.disposition(),
            Some(FailureDisposition::PreRetirement),
            "{id:?}"
        );
        assert_eq!(fail.primary.operation, "open_donor", "{id:?}");
        assert_eq!(fail.primary.path, donor.join("pkg/changed.txt"), "{id:?}");
        assert_eq!(fail.raw_os_error(), Some(libc::EACCES), "{id:?}");

        assert_eq!(receipt.primary.side, Some(FailureSide::Donor), "{id:?}");
        assert_eq!(
            receipt.primary.disposition,
            Some(FailureDisposition::PreRetirement),
            "{id:?}"
        );
        assert_eq!(receipt.primary.stage, "open_donor", "{id:?}");
        assert_eq!(
            receipt.primary.path,
            donor.join("pkg/changed.txt"),
            "{id:?}"
        );
        assert_eq!(receipt.primary.raw_os_error, Some(libc::EACCES), "{id:?}");
    }

    // Existing receiver files survived PreRetirement intact (same bytes AND same inodes!).
    assert_eq!(
        fs::read(target_a.join("pkg/changed.txt")).unwrap(),
        OLD_A_BYTES
    );
    assert_eq!(
        fs::symlink_metadata(target_a.join("pkg/changed.txt"))
            .unwrap()
            .ino(),
        a_old_ino
    );
    assert_eq!(
        fs::read(target_a.join("pkg/local_keep.txt")).unwrap(),
        LOCAL_KEEP_A_BYTES
    );
    assert_eq!(
        fs::read(target_c.join("pkg/changed.txt")).unwrap(),
        OLD_C_BYTES
    );
    assert_eq!(
        fs::symlink_metadata(target_c.join("pkg/changed.txt"))
            .unwrap()
            .ino(),
        c_old_ino
    );
    assert!(!target_b.join("pkg/changed.txt").exists());
}

/// Post-publication cleanup failure (`PublicationPolicy::RequirePrivate`
/// wrapper cleanup fault on C): preserves `published_roots == 1`, visible
/// credit, and `FailureDisposition::PublishedCleanupFailed` while sibling
/// lanes A and B complete cleanly.
#[cfg(unix)]
#[test]
fn post_publication_wrapper_cleanup_failure_preserves_publication_credit_and_isolates_siblings() {
    for (tag, order) in [
        (
            "post-pub-cleanup-abc",
            [ReceiverId::A, ReceiverId::B, ReceiverId::C],
        ),
        (
            "post-pub-cleanup-cba",
            [ReceiverId::C, ReceiverId::B, ReceiverId::A],
        ),
    ] {
        let s = Scratch::new(tag);
        let donor = s.path("donor");
        populate_donor(&donor);
        let donor_before = DonorImmutabilitySnapshot::capture(&donor);

        // Absent target roots under 0o755 parent -> Tier 2 PrivateStage wrapper.
        let roots: BTreeMap<ReceiverId, PathBuf> = order
            .iter()
            .map(|&id| (id, s.path(id.dir_name())))
            .collect();

        let lanes: Vec<_> = order
            .iter()
            .map(|&id| {
                let faults = StreamFaults::new();
                if id == ReceiverId::C {
                    faults.inject_wrapper_cleanup_error("", "injected wrapper cleanup error on C");
                }
                StreamLaneSpec::writer(
                    &roots[&id],
                    ScopeOptions {
                        copy_policy: CopyPolicy::Copy,
                        publication: PublicationPolicy::RequirePrivate,
                        faults,
                        ..ScopeOptions::default()
                    },
                )
            })
            .collect();

        let report = SyncStream::bind(
            CohortObsPolicy::new(&order),
            MirrorEffectPolicy::default(),
            &donor,
            lanes,
            SyncStreamConfig {
                fail_policy: FailPolicy::ContinueOtherLanes,
                ..SyncStreamConfig::default()
            },
        )
        .unwrap()
        .run_to_completion()
        .unwrap();

        assert_eq!(
            DonorImmutabilitySnapshot::capture(&donor),
            donor_before,
            "{tag}"
        );
        assert_receiver_inode_isolation(
            &donor,
            &[
                roots[&ReceiverId::A].as_path(),
                roots[&ReceiverId::B].as_path(),
                roots[&ReceiverId::C].as_path(),
            ],
        );

        for (idx, &id) in order.iter().enumerate() {
            let lane = &report.lanes[idx];
            if id == ReceiverId::C {
                assert!(
                    matches!(lane.outcome, LaneOutcome::Failed { .. }),
                    "{tag}: C must report wrapper cleanup failure"
                );
                assert_eq!(
                    lane.accounting.published_roots, 1,
                    "{tag}: published root credit must survive"
                );
                assert!(
                    lane.accounting.visible_completed > 0,
                    "{tag}: visible credit must survive"
                );

                let fail = lane
                    .project_failure_with_roots(&donor, &roots[&id])
                    .expect("projected Failure");
                let receipt = lane
                    .project_failure_receipt_with_roots(&donor, &roots[&id])
                    .expect("projected Receipt");
                assert_eq!(fail.side(), Some(FailureSide::Target), "{tag}");
                assert_eq!(
                    fail.disposition(),
                    Some(FailureDisposition::PublishedCleanupFailed),
                    "{tag}"
                );
                assert_eq!(fail.primary.operation, "remove_private_wrapper", "{tag}");
                assert_eq!(receipt.published_roots, 1, "{tag}");
                assert_eq!(
                    receipt.visible_completed, lane.accounting.visible_completed,
                    "{tag}"
                );
                assert_eq!(
                    receipt.primary.disposition,
                    Some(FailureDisposition::PublishedCleanupFailed),
                    "{tag}"
                );

                // Because publication succeeded before wrapper rmdir failed, C's
                // published directory contains the complete expected tree!
                assert_eq!(
                    TreeSnapshot::capture(&roots[&id]),
                    expected_tree_for(ReceiverId::C, false),
                    "{tag}"
                );
            } else {
                assert_eq!(
                    lane.outcome,
                    LaneOutcome::Completed,
                    "{tag}: sibling {id:?} must complete"
                );
                assert!(lane.accounting.policy.satisfied, "{tag}");
                assert_eq!(lane.accounting.published_roots, 1, "{tag}");
                assert_eq!(
                    TreeSnapshot::capture(&roots[&id]),
                    expected_tree_for(id, false),
                    "{tag}"
                );
            }
        }
    }
}

/// Helper running N identical receivers (starting in Receiver B's shape) either
/// in one joined walk or as N independent walks, returning `ObservationCountersSnapshot`.
fn measure_identical_receivers_run(
    tag: &str,
    count: usize,
    execution: Execution,
    #[cfg(feature = "parallel")] pool: Option<&rayon::ThreadPool>,
) -> ObservationCountersSnapshot {
    let s = Scratch::new(tag);
    let donor = s.path("donor");
    populate_donor(&donor);
    let donor_before = DonorImmutabilitySnapshot::capture(&donor);

    let receivers: Vec<ReceiverId> = vec![ReceiverId::B; count];
    let roots: Vec<PathBuf> = (0..count)
        .map(|i| {
            let p = s.path(&format!("recv_{i}"));
            populate_receiver(&p, ReceiverId::B);
            p
        })
        .collect();

    let lanes: Vec<_> = roots
        .iter()
        .map(|p| {
            StreamLaneSpec::writer(
                p,
                ScopeOptions {
                    copy_policy: CopyPolicy::Copy,
                    ..ScopeOptions::default()
                },
            )
        })
        .collect();

    let stream = SyncStream::bind(
        CohortObsPolicy::new(&receivers),
        MirrorEffectPolicy::default(),
        &donor,
        lanes,
        SyncStreamConfig {
            walker: WalkerConfig {
                execution,
                ..WalkerConfig::default()
            },
            ..SyncStreamConfig::default()
        },
    )
    .unwrap();

    #[cfg(feature = "parallel")]
    let report = match pool {
        Some(p) => p.install(|| stream.run_to_completion_in_pool(p)).unwrap(),
        None => stream.run_to_completion().unwrap(),
    };
    #[cfg(not(feature = "parallel"))]
    let report = stream.run_to_completion().unwrap();

    assert_eq!(DonorImmutabilitySnapshot::capture(&donor), donor_before);
    let root_refs: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
    assert_receiver_inode_isolation(&donor, &root_refs);
    for (idx, root) in roots.iter().enumerate() {
        assert_eq!(report.lanes[idx].outcome, LaneOutcome::Completed);
        assert_eq!(
            TreeSnapshot::capture(root),
            expected_tree_for(ReceiverId::B, false)
        );
        assert_no_stage_artifacts(root);
    }
    report.metrics.observation
}

/// Shared-donor read counting: ONE joined N=3 cohort walk keeps
/// `donor_listings` (`readdir`) and `donor_metadata_acquisitions` (`lstat`)
/// strictly at 1x (identical to 1 single-receiver walk, NOT 3x!), while
/// per-target work scales cleanly with N=3.
#[test]
fn joined_n3_cohort_shares_donor_reads_1x_vs_three_independent_walks() {
    let single = measure_identical_receivers_run(
        "count-single-0",
        1,
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );
    let indep_1 = measure_identical_receivers_run(
        "count-single-1",
        1,
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );
    let indep_2 = measure_identical_receivers_run(
        "count-single-2",
        1,
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );
    let indep_donor_listings =
        single.donor_listings + indep_1.donor_listings + indep_2.donor_listings;
    let indep_donor_lstat = single.donor_metadata_acquisitions
        + indep_1.donor_metadata_acquisitions
        + indep_2.donor_metadata_acquisitions;
    let indep_donor_links = single.donor_link_acquisitions
        + indep_1.donor_link_acquisitions
        + indep_2.donor_link_acquisitions;
    let indep_target_listings =
        single.target_listings + indep_1.target_listings + indep_2.target_listings;
    let indep_target_lstat = single.target_metadata_acquisitions
        + indep_1.target_metadata_acquisitions
        + indep_2.target_metadata_acquisitions;
    let indep_comparisons = single.comparisons_evaluated
        + indep_1.comparisons_evaluated
        + indep_2.comparisons_evaluated;

    let joined = measure_identical_receivers_run(
        "count-joined-n3",
        3,
        Execution::Sequential,
        #[cfg(feature = "parallel")]
        None,
    );

    eprintln!(
        "donor_sharing_counts: joined_n3(donor_readdir={}, donor_lstat={}, donor_readlink={}, target_readdir={}, target_lstat={}, cmp={}) vs 3x_independent(donor_readdir={}, donor_lstat={}, donor_readlink={}, target_readdir={}, target_lstat={}, cmp={})",
        joined.donor_listings,
        joined.donor_metadata_acquisitions,
        joined.donor_link_acquisitions,
        joined.target_listings,
        joined.target_metadata_acquisitions,
        joined.comparisons_evaluated,
        indep_donor_listings,
        indep_donor_lstat,
        indep_donor_links,
        indep_target_listings,
        indep_target_lstat,
        indep_comparisons,
    );

    assert!(single.donor_listings > 0, "donor must be listed");
    assert!(
        single.donor_metadata_acquisitions > 0,
        "donor metadata must be acquired"
    );

    // Shared donor work stays strictly 1x in the joined N=3 walk!
    assert_eq!(
        joined.donor_listings, single.donor_listings,
        "donor readdir must stay 1x"
    );
    assert_eq!(
        joined.donor_metadata_acquisitions, single.donor_metadata_acquisitions,
        "donor lstat must stay 1x"
    );
    assert_eq!(
        joined.donor_link_acquisitions, single.donor_link_acquisitions,
        "donor readlink must stay 1x"
    );
    assert_eq!(joined.donor_listings * 3, indep_donor_listings);
    assert_eq!(joined.donor_metadata_acquisitions * 3, indep_donor_lstat);

    // Per-target work scales cleanly 3x with N=3 receivers.
    assert_eq!(joined.target_listings, indep_target_listings);
    assert_eq!(joined.target_metadata_acquisitions, indep_target_lstat);
    assert_eq!(joined.comparisons_evaluated, indep_comparisons);
    assert_eq!(joined.lanes.len(), 3);
    for lane_snap in &joined.lanes {
        assert_eq!(*lane_snap, single.lanes[0]);
    }
}

/// Borrowed Rayon pool (`Execution::Parallel`) produces exact identical final
/// trees, accounting, and 1x donor-read sharing as `Execution::Sequential`.
#[cfg(feature = "parallel")]
#[test]
fn cohort_release_scenario_parallel_borrowed_pool_matches_sequential_and_shares_donor_reads() {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap();

    // Release cohort [A, B, C] and [C, B, A]: sequential vs borrowed Rayon pool.
    let seq_abc = run_cohort(
        "seq-vs-par-seq-abc",
        &[ReceiverId::A, ReceiverId::B, ReceiverId::C],
        Execution::Sequential,
        None,
    );
    let par_abc = run_cohort(
        "seq-vs-par-par-abc",
        &[ReceiverId::A, ReceiverId::B, ReceiverId::C],
        Execution::Parallel,
        Some(&pool),
    );
    let par_cba = run_cohort(
        "seq-vs-par-par-cba",
        &[ReceiverId::C, ReceiverId::B, ReceiverId::A],
        Execution::Parallel,
        Some(&pool),
    );

    assert_eq!(
        par_abc, seq_abc,
        "parallel borrowed pool [A,B,C] must match sequential exactly"
    );
    assert_eq!(
        par_cba, seq_abc,
        "parallel borrowed pool [C,B,A] must match sequential exactly"
    );

    // 1x shared donor read counts hold identically under borrowed-pool Execution::Parallel.
    let single_seq =
        measure_identical_receivers_run("par-share-single", 1, Execution::Sequential, None);
    let joined_par =
        measure_identical_receivers_run("par-share-joined-n3", 3, Execution::Parallel, Some(&pool));

    assert_eq!(
        joined_par.donor_listings, single_seq.donor_listings,
        "parallel donor readdir must stay 1x"
    );
    assert_eq!(
        joined_par.donor_metadata_acquisitions, single_seq.donor_metadata_acquisitions,
        "parallel donor lstat must stay 1x"
    );
    assert_eq!(
        joined_par.donor_link_acquisitions,
        single_seq.donor_link_acquisitions
    );
    assert_eq!(joined_par.target_listings, single_seq.target_listings * 3);
    assert_eq!(
        joined_par.target_metadata_acquisitions,
        single_seq.target_metadata_acquisitions * 3
    );
    assert_eq!(
        joined_par.comparisons_evaluated,
        single_seq.comparisons_evaluated * 3
    );
}
