use diff_dirs_transfer_sync::*;
use diff_dirs_tree_api::{
    CheckError, EarlyHints, Entry, Error, NameAdmission, NoCheck, ObservationPolicy, ObserveAll, ObservedLane, PolicyError, RootAdmission, RootBinding,
    ShapeDecision, ShapeInput, SidePresence, Sides, Visit, WalkerConfig, walk_scoped,
};
use std::{ffi::OsStr, fs, os::unix::fs::PermissionsExt, path::Path};

struct Guard;
impl ObservationPolicy for Guard {
    type Context = ();
    fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        ObserveAll::including_one_sided().bind_root(r)
    }
    fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        ObserveAll::including_one_sided().shape(c, i)
    }
    fn validate_lane(&self, l: &ObservedLane<'_, ()>) -> Result<(), Error> {
        for e in l.entries() {
            if e.name == "protected" {
                return Err(Error::Refused {
                    path: e.rel.into(),
                    source: "protected".into(),
                });
            }
        }
        Ok(())
    }
    fn names(&self, _: &(), _: &Path, n: &OsStr, _: SidePresence, _: EarlyHints) -> NameAdmission {
        if n == "skipped" { NameAdmission::Prune } else { NameAdmission::Observe }
    }
}
struct Both;
impl ObservationPolicy for Both {
    type Context = ();
    fn bind_root(&self, r: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        Ok(RootAdmission::Enter {
            context: (),
            sides: if r.lane == 0 { Sides::TARGET_ONLY } else { Sides::BOTH },
        })
    }
    fn shape(&self, c: &(), i: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        ObserveAll::including_one_sided().shape(c, i)
    }
}
fn main() {
    let d = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let setup = |name: &str| {
        let dir = d.path().join(name);
        let roots = ["donor", "receiver"].map(|side| dir.join(side));
        for root in &roots {
            fs::create_dir_all(root).unwrap();
        }
        roots
    };
    let writer = |p: &Path| StreamLaneSpec::writer(p, ScopeOptions::default());
    let mirror_policy = MirrorEffectPolicy::default();
    for collapse in [false, true] {
        for facade in [false, true] {
            let [s, t] = setup(&format!("guard-{collapse}-{facade}"));
            if collapse {
                fs::write(s.join("d"), "donor").unwrap();
            }
            fs::create_dir_all(t.join("d/z")).unwrap();
            fs::write(t.join("d/z/protected"), "local").unwrap();
            let ok = if facade {
                mirror_checked(&s, &t, CopyPolicy::Copy, |e: Entry<'_>| -> Result<(), CheckError> {
                    if e.name == "protected" { Err("protected".into()) } else { Ok(()) }
                })
                .is_ok()
            } else {
                let r = SyncStream::bind(Guard, mirror_policy, &s, vec![writer(&t)], Default::default())
                    .unwrap()
                    .run_to_completion()
                    .unwrap();
                matches!(r.lanes[0].outcome, diff_dirs_tree_api::LaneOutcome::Completed)
            };
            println!(
                "collapse={collapse} facade={facade}: ok={ok}, protected survives={}",
                t.join("d/z/protected").is_file()
            );
        }
    }
    let [s, t] = setup("retained");
    fs::create_dir(t.join("dir")).unwrap();
    for n in ["remove", "skipped"] {
        fs::write(t.join("dir").join(n), b"data").unwrap();
    }
    fs::set_permissions(t.join("dir"), fs::Permissions::from_mode(0o550)).unwrap();
    let r = SyncStream::bind(Guard, mirror_policy, &s, vec![writer(&t)], Default::default())
        .unwrap()
        .run_to_completion()
        .unwrap();
    println!(
        "retained parent: {:?}, mode={:o}, chmods={}, kept={}, removed={}",
        r.lanes[0].outcome,
        fs::metadata(t.join("dir")).unwrap().permissions().mode() & 0o777,
        r.lanes[0].accounting.progress.directory_permissions_set,
        t.join("dir/skipped").exists(),
        !t.join("dir/remove").exists()
    );
    fs::set_permissions(t.join("dir"), fs::Permissions::from_mode(0o750)).unwrap();
    let [s, t] = setup("alias");
    let bound = SyncStream::bind(
        Both,
        mirror_policy,
        &s,
        vec![StreamLaneSpec::clear(&s, Default::default()), writer(&t)],
        Default::default(),
    );
    println!("clear donor alongside mirror: bind accepted={}", bound.is_ok());
    drop(bound);
    for expand in [false, true] {
        let [s, t] = setup(&format!("prune-{expand}"));
        fs::create_dir_all(s.join("d/sub")).unwrap();
        fs::write(s.join("d/sub/file"), b"data").unwrap();
        if expand {
            fs::write(t.join("d"), "old").unwrap();
        }
        let opt = ScopeOptions {
            publication: PublicationPolicy::RequirePrivate,
            ..Default::default()
        };
        let mut sync = SyncStream::bind(Guard, mirror_policy, &s, vec![StreamLaneSpec::writer(&t, opt)], Default::default()).unwrap();
        sync.step_once().unwrap();
        sync.step_once().unwrap();
        let n = sync.prune_pending_children(0);
        let r = sync.run_to_completion().unwrap();
        println!(
            "prune within expand={expand}: suppressed={n}, {:?}, {:?}, dir={}, nested={}",
            r.lanes[0].outcome,
            r.lanes[0].last_coverage,
            t.join("d").is_dir(),
            t.join("d/sub/file").exists()
        );
    }
    let [s, t] = setup("scope");
    fs::write(s.join("new"), b"new").unwrap();
    let mut walk = walk_scoped(
        &s,
        &t,
        NoCheck,
        |p: &Path| if p.as_os_str().is_empty() { Visit::PreserveTree } else { Visit::Reconcile },
    )
    .unwrap();
    println!("root preserve: yielded diff={}", walk.next().is_some());
    let [s, t] = setup("checkpoint");
    fs::create_dir(s.join("d")).unwrap();
    fs::create_dir(t.join("d")).unwrap();
    fs::write(t.join("d/local"), "old").unwrap();
    let mut q = QuiescentSync::bind(Guard, mirror_policy.with_remove_target_only(false), &s, vec![writer(&t)], Default::default()).unwrap();
    q.step_once().unwrap();
    let PauseStatus::Paused(p) = q.pause() else { panic!() };
    let mut wrong = p.clone();
    wrong.frames[0].pending_children[0].relative = "other".into();
    println!("inconsistent child accepted={}", wrong.validate().is_ok());
    drop(q);
    let q = QuiescentSync::resume(p, Guard, mirror_policy, WalkerConfig::default()).unwrap();
    let r = q.run_to_completion().unwrap();
    println!("changed settings: {:?}, local survives={}", r.lanes[0].outcome, t.join("d/local").exists());
    let [s, t] = setup("special");
    let _socket = std::os::unix::net::UnixListener::bind(t.join("special")).unwrap();
    let report = mirror(&s, &t, CopyPolicy::Copy);
    println!("target-only socket: success={}, still there={}", report.is_ok(), t.join("special").exists());
    let [s, t] = setup("listed");
    fs::create_dir(s.join("sealed")).unwrap();
    fs::write(s.join("sealed/file"), "donor").unwrap();
    fs::set_permissions(s.join("sealed"), fs::Permissions::from_mode(0o000)).unwrap();
    let direct = fs::symlink_metadata(s.join("sealed/file")).unwrap_err();
    let failure = seed_leaves(&s, &t, ["sealed/file"], CopyPolicy::Copy, NoCheck).unwrap_err();
    fs::set_permissions(s.join("sealed"), fs::Permissions::from_mode(0o700)).unwrap();
    println!(
        "listed read: direct={:?}, primary={} on target root={}, cause={}",
        direct.kind(), failure.primary.operation, failure.primary.path == t, failure.primary.cause
    );
}
