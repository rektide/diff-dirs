//! Consumer example demonstrating the borrowed 1.0 receiver readout over a
//! returned [`StreamSyncReport`] without widening the frozen public API.
//!
//! Runs the two-receiver fixture from `design/roadmap/explain1.gpt63ax.md`:
//! 1. Mixed two-receiver replay (`a` with 3 shortened `pkg/dist/*` files, `b` missing `pkg/`).
//! 2. Quiet repeat across both receivers (same donor inspection, 10 leaf comparisons, 0 installs).
//!
//! Run with:
//! `cargo run --offline --locked -p diff-dirs-transfer-sync --example explain`

#[path = "../tests/support/explain_view.rs"]
mod explain_view;

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use diff_dirs_transfer_sync::{
    CopyPolicy, EffectError, EffectPolicy, FailPolicy, LaneMode, MirrorEffectPolicy, ScopeOptions,
    SelectionBuilder, StreamLaneSpec, SyncStream, SyncStreamConfig,
};
use diff_dirs_tree_inspect::Kind;
use diff_dirs_tree_inspect::observation::{
    Available, ChildDescent, EarlyHints, NameAdmission, ObservationPolicy, ObserveAll, PolicyError,
    RootAdmission, RootBinding, ShapeDecision, ShapeInput, SidePresence, SourceObservation,
};

use explain_view::{LaneBinding, SyncReadout};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScopeNode {
    WorkspaceRoot,
    PkgRoute,
    SelectedMirror,
}

/// Scoped observation policy selecting `pkg/{cache,dist,idle}` via routing ancestor `pkg/`
/// while excluding unrelated workspace entries (`tracked`, `.gitignore`, `other`).
#[derive(Clone, Copy, Debug, Default)]
struct SelectedRootsObs;

impl ObservationPolicy for SelectedRootsObs {
    type Context = ScopeNode;

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<ScopeNode>, PolicyError> {
        match ObserveAll::including_one_sided().bind_root(root)? {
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
        let base = ObserveAll::including_one_sided().shape(&(), input)?;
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

/// Effect policy materializing absent `pkg/` lazily via `create_if_needed`, traversing
/// paired `pkg/`, and delegating selected roots (`cache`, `dist`, `idle`) to `MirrorEffectPolicy`.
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

fn create_symlink_or_fallback(target: &str, link: impl AsRef<Path>) {
    let p = link.as_ref();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, p).unwrap();
    #[cfg(not(unix))]
    write_regular(p, target.as_bytes(), UNIX_EPOCH + Duration::from_secs(1_700_000_000));
}

fn populate_donor(donor: &Path, mtime: SystemTime) {
    fs::create_dir_all(donor).unwrap();
    write_regular(donor.join("tracked"), b"tracked-file\n", mtime);
    write_regular(donor.join(".gitignore"), b"pkg/*/\nother/\n", mtime);
    write_regular(donor.join("other/skip.txt"), b"unselected", mtime);

    let big_payload = vec![b'P'; 65_536];
    write_regular(donor.join("pkg/cache/p"), &big_payload, mtime);
    create_symlink_or_fallback("p", donor.join("pkg/cache/link"));

    for idx in 1..=3 {
        let data = vec![b'0' + idx as u8; 64];
        write_regular(donor.join(format!("pkg/dist/f{idx}")), &data, mtime);
    }
    fs::create_dir_all(donor.join("pkg/idle")).unwrap();
}

fn main() {
    let scratch_base =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/explain-example");
    fs::create_dir_all(&scratch_base).unwrap();
    let scratch = tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(fs::canonicalize(&scratch_base).unwrap())
        .unwrap();

    let donor = scratch.path().join("donor");
    let recv_a = scratch.path().join("a");
    let recv_b = scratch.path().join("b");
    let mtime = UNIX_EPOCH + Duration::from_secs(1_750_000_000);
    let old_mtime = UNIX_EPOCH + Duration::from_secs(1_750_000_001);

    populate_donor(&donor, mtime);

    // Prepare receiver `a`: initially seeded identically, then shorten its 3 `pkg/dist/*` files to 1 byte.
    populate_donor(&recv_a, mtime);
    for idx in 1..=3 {
        write_regular(recv_a.join(format!("pkg/dist/f{idx}")), b"x", old_mtime);
    }

    // Prepare receiver `b`: tracked files present, entire `pkg/` directory missing.
    fs::create_dir_all(&recv_b).unwrap();
    write_regular(recv_b.join("tracked"), b"tracked-file\n", mtime);
    write_regular(recv_b.join(".gitignore"), b"pkg/*/\nother/\n", mtime);
    write_regular(recv_b.join("other/skip.txt"), b"unselected", mtime);

    let opts = ScopeOptions::default().with_copy_policy(CopyPolicy::ReflinkOrCopy);
    let mode_a = LaneMode::Writer(opts.clone());
    let mode_b = LaneMode::Writer(opts);

    let run_once = |label: &str| {
        let specs = vec![
            StreamLaneSpec {
                target_root: recv_a.clone(),
                mode: mode_a.clone(),
                operation: diff_dirs_transfer_sync::WriteOperation::Mirror,
                absent_root_mode: 0o755,
            },
            StreamLaneSpec {
                target_root: recv_b.clone(),
                mode: mode_b.clone(),
                operation: diff_dirs_transfer_sync::WriteOperation::Mirror,
                absent_root_mode: 0o755,
            },
        ];
        let bindings = [
            LaneBinding {
                name: "a",
                mode: &mode_a,
                target_root: &recv_a,
            },
            LaneBinding {
                name: "b",
                mode: &mode_b,
                target_root: &recv_b,
            },
        ];
        // Note: `collect_observed_summary` intentionally stays `false` (default fast path).
        let config = SyncStreamConfig::default().with_fail_policy(FailPolicy::SoftFailFast);
        let result = SyncStream::bind(
            SelectedRootsObs,
            SelectedRootsEffect::default(),
            &donor,
            specs,
            config,
        )
        .and_then(SyncStream::run_to_completion);

        let readout = SyncReadout::from_result(&donor, &bindings, &result);
        println!("=== {label} ===");
        print!("{readout}");
    };

    run_once("Mixed two-receiver replay (a: 3 shortened dist files, b: missing pkg/)");
    println!();
    run_once("Quiet repeat (both receivers synchronized, collect_observed_summary=false)");
}
