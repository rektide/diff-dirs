use diff_dirs_transfer_sync::{
    CopyPolicy, CreateMode, FailPolicy, MirrorEffectPolicy, PauseStatus, QuiescentSync, ScopeOptions, StreamLaneSpec, SyncStream, SyncStreamConfig,
};
use diff_dirs_tree_compare::WalkerConfig;
use diff_dirs_tree_inspect::observation::*;
use std::{
    ffi::OsStr,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};
fn main() {
    let tmp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let base = tmp.path();
    let setup = |case: &str| {
        let d = base.join(case);
        for x in ["s", "a", "b"] {
            fs::create_dir_all(d.join(x)).unwrap();
        }
        (d.join("s"), d.join("a"), d.join("b"))
    };
    let writer = |p: &Path| StreamLaneSpec::writer(p, ScopeOptions::default());
    let run = |s: &Path, a: &Path, e| {
        SyncStream::bind(ObserveAll::including_one_sided(), e, s, vec![writer(a)], Default::default())
            .unwrap()
            .run_to_completion()
            .unwrap()
            .lanes
            .remove(0)
    };
    let mirror = MirrorEffectPolicy::default();
    if std::env::args().nth(1).as_deref() == Some("trace") {
        let (s, a, _) = setup("trace");
        fs::create_dir(s.join("payload")).unwrap();
        for i in 0..64 {
            fs::write(s.join(format!("payload/{i:02}")), b"1").unwrap();
        }
        let opts = ScopeOptions {
            copy_policy: CopyPolicy::ReflinkRequired,
            ..Default::default()
        };
        let report = SyncStream::bind(
            ObserveAll::including_one_sided(),
            mirror,
            &s,
            vec![StreamLaneSpec::writer(&a, opts)],
            Default::default(),
        )
        .unwrap()
        .run_to_completion()
        .unwrap();
        println!("trace: {:?}, {:?}", report.metrics, report.lanes[0].accounting);
        return;
    }
    let (s, a, _) = setup("missing");
    fs::write(a.join("local"), b"mine").unwrap();
    let r = run(&s.join("absent"), &a, mirror);
    println!(
        "missing donor: {:?} local present {} removed {}",
        r.outcome,
        a.join("local").exists(),
        r.accounting.progress.files_removed
    );
    let (s, a, b) = setup("link");
    fs::write(s.join("new"), b"new").unwrap();
    symlink(&b, a.join("alias")).unwrap();
    let r = run(&s, &a.join("alias"), mirror);
    println!("target symlink: {:?} new in referent {}", r.outcome, b.join("new").exists());
    let (s, a, _) = setup("update");
    fs::write(s.join("d"), b"new").unwrap();
    fs::create_dir(a.join("d")).unwrap();
    fs::write(a.join("d/local"), b"mine").unwrap();
    let r = run(&s, &a, mirror.with_remove_target_only(false));
    println!(
        "keep target-only: {:?} old descendant present {} removed {}",
        r.outcome,
        a.join("d/local").exists(),
        r.accounting.progress.files_removed
    );
    let (s, a, b) = setup("lane");
    fs::write(s.join("d"), b"new").unwrap();
    fs::create_dir(b.join("d")).unwrap();
    fs::write(b.join("d/local"), b"mine").unwrap();
    let r = SyncStream::bind(Filter, mirror, &s, vec![writer(&a), writer(&b)], Default::default())
        .unwrap()
        .run_to_completion()
        .unwrap();
    println!(
        "collapse lane 1: {:?} old descendant present {}",
        r.lanes[1].outcome,
        b.join("d/local").exists()
    );
    let (s, a, b) = setup("soft");
    fs::create_dir(s.join("later")).unwrap();
    fs::write(s.join("later/x"), b"new").unwrap();
    fs::write(a.join("deny"), b"deny").unwrap();
    let r = SyncStream::bind(
        Filter,
        mirror,
        &s,
        vec![writer(&a), writer(&b)],
        SyncStreamConfig {
            fail_policy: FailPolicy::SoftFailFast,
            ..Default::default()
        },
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    println!(
        "soft: {:?} | {:?} later file in B {}",
        r.lanes[0].outcome,
        r.lanes[1].outcome,
        b.join("later/x").exists()
    );
    let (s, a, _) = setup("private");
    fs::create_dir_all(s.join("d/sub")).unwrap();
    fs::write(s.join("d/sub/file"), b"data").unwrap();
    for mode in [CreateMode::PrivateStaged, CreateMode::VisibleDirect] {
        let dir = a.join(format!("{mode:?}"));
        fs::create_dir(&dir).unwrap();
        let r = run(&s, &dir, mirror.with_create_mode(mode));
        println!("nested {mode:?}: {:?} {:?}", r.outcome, r.accounting);
    }
    let (s, a, _) = setup("prune");
    for root in [&s, &a] {
        fs::create_dir(root.join("p")).unwrap();
    }
    fs::write(a.join("p/skip"), b"skip").unwrap();
    let r = SyncStream::bind(Filter, mirror, &s, vec![writer(&a)], Default::default())
        .unwrap()
        .run_to_completion()
        .unwrap();
    println!(
        "nested prune: {:?} last coverage {:?} skip exists {}",
        r.lanes[0].outcome,
        r.lanes[0].last_coverage,
        a.join("p/skip").exists()
    );
    let (s, a, _) = setup("width");
    for i in 0..64 {
        fs::create_dir(s.join(i.to_string())).unwrap();
    }
    let mut q = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        mirror.with_create_mode(CreateMode::PrivateStaged),
        &s,
        vec![writer(&a)],
        Default::default(),
    )
    .unwrap();
    q.step_once().unwrap();
    println!(
        "width: pinned {} entries {} routes {} live groups {}",
        q.is_pinned(),
        fs::read_dir(&a).unwrap().count(),
        q.stream().metrics().active_route_nodes,
        q.stream().metrics().active_live_batches
    );
    let parts = q.drain_and_pause().unwrap();
    println!(
        "drained: finished {} visible {} pending frames {} json bytes {}",
        parts.lanes[0].finishes.len(),
        parts.lanes[0].visible_completed,
        parts.frames.len(),
        serde_json::to_vec(&parts).unwrap().len()
    );
    let (s, a, _) = setup("resume");
    for root in [&s, &a] {
        fs::create_dir(root.join("d")).unwrap();
    }
    fs::write(a.join("d/local"), b"mine").unwrap();
    let mut q = QuiescentSync::bind(
        ObserveAll::including_one_sided(),
        mirror.with_remove_target_only(false),
        &s,
        vec![writer(&a)],
        Default::default(),
    )
    .unwrap();
    q.step_once().unwrap();
    let PauseStatus::Paused(part) = q.pause() else { panic!() };
    drop(q);
    let mut wrong = part.clone();
    wrong.frames[0].pending_children[0].relative = PathBuf::from("unrelated");
    println!("unrelated pending relative validates: {:?}", wrong.validate());
    let r = QuiescentSync::resume(part.clone(), ObserveAll::including_one_sided(), mirror, WalkerConfig::default())
        .unwrap()
        .run_to_completion()
        .unwrap();
    println!("changed effect policy: {:?} local present {}", r.lanes[0].outcome, a.join("d/local").exists());
    use std::os::unix::ffi::OsStringExt;
    for root in [&s, &a] {
        fs::create_dir(root.join(std::ffi::OsString::from_vec(vec![255]))).unwrap();
    }
    let mut q = QuiescentSync::bind(ObserveAll::including_one_sided(), mirror, &s, vec![writer(&a)], Default::default()).unwrap();
    q.step_once().unwrap();
    let PauseStatus::Paused(part) = q.pause() else { panic!() };
    println!("native JSON: {:?}", serde_json::to_vec(&part).err());
    let (s, a, _) = setup("drop");
    fs::write(s.join("x"), b"new").unwrap();
    fs::set_permissions(&a, fs::Permissions::from_mode(0o550)).unwrap();
    let mut q = SyncStream::bind(ObserveAll::including_one_sided(), mirror, &s, vec![writer(&a)], Default::default()).unwrap();
    q.step_once().unwrap();
    drop(q);
    println!("drop 0550 after first step: {:o}", fs::metadata(&a).unwrap().permissions().mode() & 0o7777);
    fs::set_permissions(&a, fs::Permissions::from_mode(0o750)).unwrap();
    let (s, a, _) = setup("setgid");
    fs::create_dir(s.join("d")).unwrap();
    fs::set_permissions(s.join("d"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&a, fs::Permissions::from_mode(0o2755)).unwrap();
    let r = run(&s, &a, mirror);
    println!(
        "setgid: {:?}, new directory mode {:o}",
        r.outcome,
        fs::metadata(a.join("d")).unwrap().permissions().mode() & 0o7777
    );
    let (s, a, _) = setup("replace");
    fs::write(s.join("x"), b"newer").unwrap();
    fs::write(a.join("x"), b"old").unwrap();
    let opts = ScopeOptions::default();
    opts.faults.inject_clone_error("x", "after unlink");
    let r = SyncStream::bind(
        ObserveAll::including_one_sided(),
        mirror,
        &s,
        vec![StreamLaneSpec::writer(&a, opts)],
        Default::default(),
    )
    .unwrap()
    .run_to_completion()
    .unwrap();
    println!(
        "failed direct replacement: {:?}, path exists {}, reported removals {}",
        r.lanes[0].outcome,
        a.join("x").exists(),
        r.lanes[0].accounting.progress.files_removed
    );
    let (s, a, _) = setup("prune_writer");
    fs::create_dir(s.join("payload")).unwrap();
    let mut st = SyncStream::bind(
        ObserveAll::including_one_sided(),
        mirror.with_create_mode(CreateMode::PrivateStaged),
        &s,
        vec![writer(&a)],
        Default::default(),
    )
    .unwrap();
    st.step_once().unwrap();
    let pruned = st.walker_mut().prune_top_children(0);
    let r = st.run_to_completion().unwrap();
    let stages = fs::read_dir(a)
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().as_encoded_bytes().starts_with(b".diff-dirs-stage-"))
        .count();
    println!(
        "pruned writer: {pruned}, outcome {:?}, last coverage {:?}, stages {stages}",
        r.lanes[0].outcome, r.lanes[0].last_coverage
    );
}
struct Filter;
impl ObservationPolicy for Filter {
    type Context = ();
    fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        ObserveAll::including_one_sided().bind_root(r)
    }
    fn names(&self, _: &(), _: &Path, n: &OsStr, _: SidePresence, _: EarlyHints) -> NameAdmission {
        if n == "skip" { NameAdmission::Prune } else { NameAdmission::Observe }
    }
    fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        if i.name == "deny" || (i.lane == 1 && i.name == "local") {
            return Err(PolicyError::new("refused"));
        }
        if i.name == "local" {
            println!("shape for d/local: lane {} parent {:?}", i.lane, i.parent_rel);
        }
        ObserveAll::including_one_sided().shape(c, i)
    }
}
