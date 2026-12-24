use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use clap::{Parser, Subcommand, ValueEnum};
use diff_dirs_examples_reconcile::{
    PolicyConfig, ReconcilePolicy, Result, Rules, default_effect_policy,
    native::{NativeString, assignment},
    transport,
};
use diff_dirs_transfer_sync::{
    CopyPolicy, PauseStatus, QuiescentSync, ScopeOptions, StreamLaneSpec, SyncStreamConfig,
};
use diff_dirs_tree_compare::{LaneOutcome, WalkerConfig};

#[derive(Parser)]
#[command(
    about = "Bounded source-to-many streaming reconciliation with PartsV7 fresh-process continuation"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum CopyMode {
    Copy,
    ReflinkRequired,
    ReflinkOrCopy,
}

impl From<CopyMode> for CopyPolicy {
    fn from(v: CopyMode) -> Self {
        match v {
            CopyMode::Copy => Self::Copy,
            CopyMode::ReflinkRequired => Self::ReflinkRequired,
            CopyMode::ReflinkOrCopy => Self::ReflinkOrCopy,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    Start {
        #[arg(long)]
        source: PathBuf,
        #[arg(long = "target", required = true)]
        targets: Vec<OsString>,
        #[arg(long, value_enum)]
        copy_policy: CopyMode,
        /// Preserve ID=RELATIVE before child metadata acquisition.
        #[arg(long)]
        preserve: Vec<OsString>,
        /// Refuse an actual ID=RELATIVE slot; useful for returned-failure examples.
        #[arg(long)]
        refuse: Vec<OsString>,
        #[arg(long)]
        cursor: PathBuf,
        /// Maximum Walker steps to execute before pausing (`0` pauses immediately).
        #[arg(long)]
        steps: usize,
        /// Drain pinned regions through closing Step::Finish when pausing.
        #[arg(long, default_value_t = false)]
        drain: bool,
    },
    Resume {
        #[arg(long)]
        cursor: PathBuf,
        /// Maximum Walker steps to execute before pausing (`0` runs to completion).
        #[arg(long)]
        steps: usize,
        /// Drain pinned regions through closing Step::Finish when pausing.
        #[arg(long, default_value_t = false)]
        drain: bool,
        /// Prune pending unentered children for these target IDs before stepping.
        #[arg(long)]
        prune: Vec<String>,
        /// Abort all active lanes and unwind open scopes cleanly.
        #[arg(long, default_value_t = false)]
        abort: bool,
    },
}

fn main() -> Result<()> {
    let hooks = Arc::new(AtomicU64::new(0));
    let (mut sync, config, cursor, max_steps, drain, prune, do_abort, source_root, target_roots) =
        match Cli::parse().command {
            Command::Start {
                source,
                targets,
                copy_policy,
                preserve,
                refuse,
                cursor,
                steps,
                drain,
            } => {
                let parsed_targets: Vec<_> = targets
                    .iter()
                    .map(|v| assignment(v))
                    .collect::<Result<_>>()?;
                let mut rules_by_lane: Vec<(String, Rules)> = parsed_targets
                    .iter()
                    .map(|(id, _)| (id.clone(), Rules::default()))
                    .collect();
                for value in preserve {
                    let (id, p) = assignment(&value)?;
                    let (_, r) = rules_by_lane
                        .iter_mut()
                        .find(|(k, _)| k == &id)
                        .ok_or("preserve names unknown target")?;
                    r.preserve.push(NativeString::new(p.as_os_str()));
                }
                for value in refuse {
                    let (id, p) = assignment(&value)?;
                    let (_, r) = rules_by_lane
                        .iter_mut()
                        .find(|(k, _)| k == &id)
                        .ok_or("refuse names unknown target")?;
                    if r.refuse.replace(NativeString::new(p.as_os_str())).is_some() {
                        return Err("only one refusal per target".into());
                    }
                }
                let config: Vec<PolicyConfig> = rules_by_lane
                    .into_iter()
                    .map(|(target, rules)| {
                        rules.validate()?;
                        let descriptor = rules.descriptor()?;
                        Ok(PolicyConfig {
                            target,
                            descriptor,
                            rules,
                        })
                    })
                    .collect::<Result<_>>()?;
                let target_roots: Vec<PathBuf> =
                    parsed_targets.iter().map(|(_, p)| p.clone()).collect();
                let cursor = transport::publication_path(&cursor, &source, &target_roots)?;
                let policy = ReconcilePolicy::from_configs(&config, hooks.clone())?;
                let specs: Vec<StreamLaneSpec> = target_roots
                    .iter()
                    .map(|root| {
                        StreamLaneSpec::writer(
                            root,
                            ScopeOptions {
                                copy_policy: copy_policy.into(),
                                ..ScopeOptions::default()
                            },
                        )
                    })
                    .collect();
                let sync = QuiescentSync::bind(
                    policy,
                    default_effect_policy(),
                    &source,
                    specs,
                    SyncStreamConfig::default(),
                )?;
                (
                    sync,
                    config,
                    cursor,
                    Some(steps),
                    drain,
                    Vec::new(),
                    false,
                    source,
                    target_roots,
                )
            }
            Command::Resume {
                cursor,
                steps,
                drain,
                prune,
                abort,
            } => {
                let (parts, config) = transport::read(&cursor)?;
                let source_root = parts.source_root.clone();
                let target_roots: Vec<PathBuf> =
                    parts.lanes.iter().map(|l| l.target_root.clone()).collect();
                let cursor = transport::publication_path(&cursor, &source_root, &target_roots)?;
                let policy = ReconcilePolicy::from_configs(&config, hooks.clone())?;
                let sync = QuiescentSync::resume(
                    parts,
                    policy,
                    default_effect_policy(),
                    WalkerConfig::default(),
                )?;
                let limit = if steps == 0 { None } else { Some(steps) };
                (
                    sync,
                    config,
                    cursor,
                    limit,
                    drain,
                    prune,
                    abort,
                    source_root,
                    target_roots,
                )
            }
        };
    let _ = (&source_root, &target_roots);

    for target_id in &prune {
        let idx = config
            .iter()
            .position(|c| &c.target == target_id)
            .ok_or("prune names unknown target")?;
        sync.prune_pending_children(idx);
    }

    let mut steps_taken = 0usize;
    if do_abort {
        let _ = sync.abort_and_drain("caller requested abort")?;
    } else {
        while !sync.is_finished() {
            if let Some(limit) = max_steps {
                if steps_taken >= limit {
                    break;
                }
                if !drain && !sync.is_pinned() && sync.next_step_would_enter_pinned() {
                    // Under a hard `--steps N` budget without `--drain`, stop cleanly at the
                    // quiescent parent boundary BEFORE entering a pinned child (`CreateDir` /
                    // `Expand` / `RemoveDir` / `CreateIfNeeded`) that cannot pause inside.
                    break;
                }
            }
            if !sync.step_once()? {
                break;
            }
            steps_taken += 1;
        }
    }

    let (stop_reason, saved_parts) = if sync.is_finished() {
        ("Done", Some(sync.drain_and_pause()?))
    } else if drain {
        ("DrainedPause", Some(sync.drain_and_pause()?))
    } else {
        match sync.pause()? {
            PauseStatus::Paused(parts) => ("Paused", Some(parts)),
            PauseStatus::BusyPinnedRegion => ("BusyPinnedRegion", None),
        }
    };

    let report = sync.report_snapshot();
    let mut cursor_superseded = false;
    if let Some(parts) = &saved_parts {
        if let Err(err) = transport::write(&cursor, parts, config.clone()) {
            if steps_taken > 0 && cursor.exists() {
                let _ = std::fs::remove_file(&cursor);
            }
            return Err(err);
        }
    } else if cursor.exists() {
        // Already inside a pinned region when the process must exit without draining:
        // remove/supersede any stale pre-mutation cursor rather than leaving it reusable.
        std::fs::remove_file(&cursor)?;
        cursor_superseded = true;
    }

    let any_failed = report
        .lanes
        .iter()
        .any(|l| matches!(l.outcome, LaneOutcome::Failed { .. }));
    let reports: Vec<_> = report
        .lanes
        .iter()
        .zip(&config)
        .map(|(lane, cfg)| {
            let (status, error) = match &lane.outcome {
                LaneOutcome::Completed => ("Completed", None),
                LaneOutcome::PrunedAtRoot => ("PrunedAtRoot", None),
                LaneOutcome::Active => ("Active", None),
                LaneOutcome::Failed { primary, .. } => ("Failed", Some(primary.to_string())),
            };
            serde_json::json!({
                "target": cfg.target,
                "status": status,
                "satisfied": lane.accounting.policy.satisfied,
                "excluded": lane.accounting.policy.excluded,
                "caller_pruned_children": lane.accounting.caller_pruned_children,
                "error": error,
                "finished_dirs": lane.finished_dirs,
                "visible_completed": lane.accounting.visible_completed,
                "completed": transport::Work::from(&lane.accounting.progress),
            })
        })
        .collect();

    let output = serde_json::json!({
        "steps": steps_taken,
        "stop": stop_reason,
        "checkpoint_written": saved_parts.is_some(),
        "cursor_superseded": cursor_superseded,
        "root_hooks": hooks.load(Ordering::Relaxed),
        "reports": reports,
    });
    let stdout = std::io::stdout();
    let mut stdout = stdout.lock();
    serde_json::to_writer(&mut stdout, &output)?;
    writeln!(stdout)?;

    if any_failed {
        std::process::exit(2);
    }
    Ok(())
}
