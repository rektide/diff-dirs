mod assessment;
pub mod fixture;
#[cfg(feature = "mirror")]
pub mod mirror;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use assessment::{Batch, Lane};
use diff_dirs_tree_api::coordinated::{Bindings, Coordinated, TargetBinding, TargetId, TargetPolicy};
use diff_dirs_tree_api::{
    Comparison, DirDiff, DirectoryAdmission, DirectoryPlan, DirectoryRequest, Execution, InspectionEpoch, Kind, Mirror, NoExecutionDemand, NoVisitor,
    ObservationResources, PreparedDirectory, Purpose, SourceCacheLimits, SourceSession, StatKey, Summary, TargetInspection, inspect_directory, inspect_group,
    walk,
};

pub use assessment::{Counts, DirectoryResult, Sides};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Ordinary drift reporter: differences only, with the walker owning paired
/// descent. The sink can stream output without retaining the whole report.
pub fn drift(source: &Path, target: &Path, mut emit: impl FnMut(DirDiff)) -> Result<Summary> {
    let mut walk = walk(source, target)?;
    for diff in &mut walk {
        emit(diff?);
    }
    Ok(walk.into_summary())
}

/// Reproduce the cursor example's public inspector call, including its
/// operation-purpose labels. The reducer chooses directory sides from facts.
pub fn assess_legacy(source: &Path, targets: &[PathBuf], emit: impl FnMut(DirectoryResult)) -> Result<()> {
    assessment::assess(
        targets.len(),
        |relative, lanes| {
            lanes
                .iter()
                .map(|lane| inspect_legacy(source, &targets[lane.target], relative, lane.sides))
                .collect()
        },
        |_, _, _| true,
        emit,
    )
}

fn inspect_legacy(source_root: &Path, target_root: &Path, relative: &Path, sides: Sides) -> Result<Batch> {
    let source = sides.has_source().then(|| source_root.join(relative));
    let target = sides.has_target().then(|| target_root.join(relative));
    for path in source.iter().chain(&target) {
        if !std::fs::symlink_metadata(path)?.is_dir() {
            return Err(format!("scheduled route is not a directory: {path:?}").into());
        }
    }
    let purpose = match sides {
        Sides::Both => Purpose::Compare,
        Sides::SourceOnly => Purpose::Copy,
        Sides::TargetOnly => Purpose::Remove,
    };
    let plan = inspect_directory(source_root, target_root, relative, source.as_deref(), target.as_deref(), purpose, &NoVisitor)?;
    Ok(project_legacy(&plan))
}

fn project_legacy(plan: &DirectoryPlan) -> Batch {
    let mut batch = Batch::default();
    for entry in plan.operations().entries() {
        batch.observe(
            entry.name(),
            Sides::from_presence(entry.source().is_some(), entry.target().is_some()).expect("present slot"),
            entry.is_different(),
            Sides::from_presence(
                entry.source().is_some_and(|f| f.metadata().is_dir()),
                entry.target().is_some_and(|f| f.metadata().is_dir()),
            ),
        );
    }
    batch
}

/// Adapt a live inspection to counts and physical child membership. Action,
/// install/removal grants and the proposed interior role do not enter the fold.
/// The fixed baseline policy refuses unsupported entries; it does not filter.
fn project(prepared: PreparedDirectory) -> Batch {
    let mut batch = Batch::default();
    for entry in prepared.selection().entries() {
        let source = entry.source.kind();
        let target = entry.target;
        batch.observe(
            entry.name(),
            Sides::from_presence(source.is_some(), target.is_some()).expect("present slot"),
            entry.comparison == Comparison::Different,
            Sides::from_presence(source == Some(Kind::Directory), target == Some(Kind::Directory)),
        );
    }
    batch
}

/// Prototype adapter: one existing immediate group acquisition per coordinate.
/// Only the specimen's small postorder driver implements all-interior traversal.
pub fn assess_grouped(
    source: &Path,
    targets: &[PathBuf],
    descend: impl Fn(usize, &Path, Sides) -> bool,
    emit: impl FnMut(DirectoryResult),
) -> Result<DonorWork> {
    let session = no_retention(source);
    assessment::assess(
        targets.len(),
        |relative, lanes| inspect_joined(&session, targets, relative, lanes),
        descend,
        emit,
    )?;
    Ok(DonorWork::paired(&session))
}

fn inspect_joined(session: &SourceSession, targets: &[PathBuf], relative: &Path, lanes: &[Lane]) -> Result<Vec<Batch>> {
    // With physical descent and no per-lane scope, donor kind is common to the
    // participants at a coordinate. Destination kinds may differ.
    let has_source = lanes[0].sides.has_source();
    assert!(lanes.iter().all(|lane| lane.sides.has_source() == has_source));
    let source = has_source.then(|| session.root().join(relative));
    let destinations: Vec<_> = lanes
        .iter()
        .map(|lane| lane.sides.has_target().then(|| targets[lane.target].join(relative)))
        .collect();
    let epoch = InspectionEpoch::new();
    for path in source.iter().chain(destinations.iter().flatten()) {
        epoch.directory(path)?;
    }
    let requests: Vec<_> = lanes
        .iter()
        .zip(&destinations)
        .map(|(lane, path)| TargetInspection {
            target: lane.target,
            logical_root: &targets[lane.target],
            physical_directory: path.as_deref(),
            context: &(),
            policy: &Mirror,
            comparator: &StatKey,
        })
        .collect();
    let outcomes = inspect_group(
        session,
        DirectoryRequest {
            relative,
            source_directory: source.as_deref(),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        },
        &requests,
        &NoExecutionDemand,
        &epoch,
        Execution::Sequential,
    )?;
    outcomes.into_iter().map(|lane| Ok(project(lane.outcome?))).collect()
}

fn no_retention(source: &Path) -> SourceSession {
    SourceSession::with_cache_limits(
        source,
        ObservationResources::default(),
        SourceCacheLimits {
            batches: 0,
            charged_capacity: 0,
        },
    )
}

/// Source-session acquisition counters. Route checks and per-destination work
/// are outside these numbers; they are not I/O totals.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DonorWork {
    pub listings: u64,
    pub metadata: u64,
    pub links: u64,
}

impl DonorWork {
    fn paired(session: &SourceSession) -> Self {
        let work = session.diagnostics().paired;
        Self {
            listings: work.listings,
            metadata: work.metadata_acquisitions,
            links: work.link_acquisitions,
        }
    }
}

#[derive(Debug)]
pub struct Immediate {
    pub target: TargetId,
    pub counts: Counts,
    pub unvisited_directory_edges: usize,
}

#[derive(Debug)]
pub struct PairedTrace {
    pub groups: Vec<(PathBuf, Vec<Immediate>)>,
    pub root_work: DonorWork,
    pub total_work: DonorWork,
    pub summaries: Vec<(TargetId, Summary)>,
}

/// Stock coordinated comparison; lower before discarding the preparation.
/// This loop does not own child scheduling or expose a finish callback.
pub fn coordinated(source: &Path, destinations: &[PathBuf]) -> Result<PairedTrace> {
    let bindings = Bindings {
        source: source.to_owned(),
        targets: destinations
            .iter()
            .enumerate()
            .map(|(i, root)| TargetBinding::new(TargetId(i.to_string()), root.clone(), "unscoped/v1".into(), &Mirror, &StatKey))
            .collect(),
    };
    let policies: Vec<_> = bindings
        .targets
        .iter()
        .map(|target| TargetPolicy {
            target: &target.id,
            descriptor: &target.policy,
            policy: Mirror,
            comparator: StatKey,
        })
        .collect();
    let session = Arc::new(no_retention(source));
    let mut run = Coordinated::new(bindings.clone(), Execution::Sequential)?;
    run.bind_with_source(&policies, Arc::clone(&session))?;
    let mut groups = Vec::new();
    let mut root_work = DonorWork::default();
    while let Some(group) = run.next_group_with(&policies, |_, prepared| project(prepared))? {
        if group.relative.as_os_str().is_empty() {
            root_work = DonorWork::paired(&session);
        }
        let mut lanes = Vec::new();
        for lane in group.outcomes {
            let batch = lane.outcome?.value;
            lanes.push(Immediate {
                target: lane.target,
                counts: batch.counts,
                unvisited_directory_edges: batch.children.iter().filter(|(_, sides)| *sides != Sides::Both).count(),
            });
        }
        groups.push((group.relative, lanes));
    }
    Ok(PairedTrace {
        groups,
        root_work,
        total_work: DonorWork::paired(&session),
        summaries: run.prefix_summaries(),
    })
}
