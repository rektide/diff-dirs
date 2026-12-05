//! Optional production sync composition. No preceding dry-run is needed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_transfer_sync::coordinated::{LaneReport, SyncCursor, SyncRuntime, SyncTarget};
use diff_dirs_transfer_sync::{Applier, CopyPolicy};
use diff_dirs_tree_api::coordinated::TargetId;
use diff_dirs_tree_api::{Execution, Mirror, StatKey};

use crate::{DonorWork, Result, no_retention};

#[derive(Debug)]
pub struct Mirrored {
    pub lanes: Vec<LaneReport>,
    pub comparison_work: DonorWork,
    pub opaque_listings: u64,
}

pub fn run(source: &Path, targets: &[PathBuf]) -> Result<Mirrored> {
    let bindings: Result<Vec<_>> = targets
        .iter()
        .enumerate()
        .map(|(i, target)| {
            Ok(SyncTarget {
                id: TargetId(i.to_string()),
                descriptor: "unscoped-copy/v1".into(),
                applier: Applier::new_policy(source, target, CopyPolicy::Copy, Mirror, StatKey)?,
            })
        })
        .collect();
    let runtime = SyncRuntime::new(bindings?);
    let session = Arc::new(no_retention(source));
    let mut sync = SyncCursor::new(&runtime, Execution::Sequential)?;
    sync.bind_with_source(&runtime, Arc::clone(&session))?;
    while let Some(group) = sync.next_group(&runtime)? {
        for lane in group.outcomes {
            lane.outcome?;
        }
        let pending = sync.pending();
        if !pending.is_empty() {
            for applied in sync.apply_many(&runtime, &group.token, &pending)?.outcomes {
                applied.outcome?;
            }
        }
    }
    Ok(Mirrored {
        lanes: sync.reports(),
        comparison_work: DonorWork::paired(&session),
        opaque_listings: session.diagnostics().opaque.listings,
    })
}
