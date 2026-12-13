//! Manifest / listed reconciliation driven directly by the unified `Walker`
//! (`DirectoryInput::Manifest` with `DeclaredDirectory::{Exact, TargetCensus}`).
//!
//! Replaces the retired standalone recursive scheduler (`listed/runner.rs`) while
//! preserving every manifest contract:
//! - `SourceObservation::NotRequested` (0 donor syscalls on unrequested entries),
//! - `ManifestCoverage` completeness checks,
//! - `ListedIntent::{RefreshOwned, RenewOwned, CreateAbsent}`,
//! - `RetainedAttributes::ManifestExecutable` (`conform_retained_executable`),
//! - `ListedGuard` route & entry checks,
//! - non-destructive `Expand` and read-only `Walker` preflight `Collapse`.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{Metadata, Permissions};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_tree_compare::{ChildChoice, CommitPlan, LaneCommit, LaneError, LaneSpec, Step, Walker, WalkerConfig};
use diff_dirs_tree_inspect::observation::{
    Assessment, Available, DeclaredDirectory, DeclaredEntry, DirectoryInput, EarlyHints, NameAdmission, ObservationPolicy, PolicyError, RootAdmission,
    RootBinding, ShapeDecision, ShapeInput, SidePresence, Sides, SourceObservation as ObsSource,
};
use diff_dirs_tree_inspect::{
    Action, BatchInfo, Comparison, ComparisonRecipe, Container, Coordinate, DeclaredCandidate, DeclaredEntryCandidate, DeclaredRouteCandidate, Demand,
    DesiredInput, DestinationGrant, EarlyFacts, EntryFacts, FactOrigin, InspectionEpoch, Kind, LeafExpectation, LeafId, LeafKind, NodeId, Purpose,
    RemovalAuthority, SelectionDomain, Shape, Side, SideFacts, SlotId, SourceObservation as SelSource, SourceSession,
};

use crate::kernel::{self, BoundDestination, DirectoryEnd, DirectoryScope, StageSlot};
use crate::model::merge;
use crate::{Failure, Progress, Report};

use super::selection::{Context, Mode, Selector};
use super::{
    ListedCandidate, ListedGuard, ListedIntent, ListedMode, ListedOutcome, ListedReport, ListedTarget, ManifestCoverage, PreparedLeafList,
    RetainedAttributes,
};

/// Context carried inside `Walker` for each listed lane frame.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ListedWalkerContext {
    lane: usize,
    inner: Context,
}

/// Per-lane mutable execution state accumulated across `Walker` steps.
struct LaneState<'a, G: ListedGuard> {
    selector: Selector<'a, G>,
    retired: HashSet<LeafId>,
    planned: u64,
    installed: u64,
    retained: u64,
    retained_permissions_set: u64,
    policy: crate::Policy,
    result: Result<Progress, Failure>,
    failed: bool,
}

impl<G: ListedGuard> LaneState<'_, G> {
    fn retire_leaf(&mut self, leaf: LeafId) {
        let path = &self.selector.target.owned.index.leaves[leaf.0 as usize].relative;
        if self.selector.desired.index.exact_leaf(path).is_none() {
            self.retired.insert(leaf);
        }
    }

    fn retire_node(&mut self, node: NodeId) {
        let range = self.selector.target.owned.index.node(node).unwrap().leaves.clone();
        for leaf in range {
            self.retire_leaf(LeafId(leaf as u64));
        }
    }

    fn record_result(&mut self, res: Result<Progress, Failure>) {
        if res.is_err() {
            self.failed = true;
        }
        let prev = std::mem::replace(&mut self.result, Ok(Progress::default()));
        self.result = merge([prev, res]);
    }

    fn record_failure(&mut self, failure: Failure) {
        self.record_result(Err(failure));
    }
}

/// Per-frame physical scope stored directly in `Walker`'s `S` frame state.
enum ListedFrameKind {
    Root {
        root_parent: Option<DirectoryScope>,
        root_donor: Option<Permissions>,
    },
    Keep,
    Created {
        donor: Permissions,
    },
    Expand {
        slot: StageSlot,
        old_kind: Kind,
        old_attributes: Option<Box<Metadata>>,
        old_leaf: LeafId,
        donor: Permissions,
    },
}

struct ListedFrame {
    scope: DirectoryScope,
    output: PathBuf,
    inside_private: bool,
    local_progress: Result<Progress, Failure>,
    local_installed: u64,
    kind: ListedFrameKind,
}

impl ListedFrame {
    fn add_local_progress(&mut self, lane: &mut LaneState<'_, impl ListedGuard>, res: Result<Progress, Failure>) {
        if self.inside_private {
            let prev = std::mem::replace(&mut self.local_progress, Ok(Progress::default()));
            self.local_progress = merge([prev, res]);
        } else {
            lane.record_result(res);
        }
    }

    fn add_local_installed(&mut self, lane: &mut LaneState<'_, impl ListedGuard>, count: u64) {
        if self.inside_private {
            self.local_installed += count;
        } else {
            lane.installed += count;
        }
    }
}

/// `ObservationPolicy` driving declared manifest observation on the unified `Walker`.
struct ListedObservationPolicy<'a, G: ListedGuard> {
    desired: &'a PreparedLeafList,
    targets: &'a [ListedTarget<'a, G>],
    selectors: &'a [Selector<'a, G>],
    source_root: &'a Path,
}

impl<G: ListedGuard> ListedObservationPolicy<'_, G> {
    fn mode_of(mode: &Mode) -> ListedMode {
        match mode {
            Mode::Declared => ListedMode::Declared,
            Mode::Prepare => ListedMode::DesiredPreparation,
            Mode::Coupled { .. } => ListedMode::CoupledRemoval,
        }
    }
}

impl<G: ListedGuard> ObservationPolicy for ListedObservationPolicy<'_, G> {
    type Context = ListedWalkerContext;

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<Self::Context>, PolicyError> {
        let lane = root.lane;
        let selector = &self.selectors[lane];
        let need_source = !self.desired.is_empty();
        if need_source && root.source_kind != Some(Kind::Directory) {
            return Err(PolicyError::new("listed source root is not a directory"));
        }
        let target_is_dir = root.target_kind == Some(Kind::Directory);
        if root.target_kind.is_some() && !target_is_dir {
            return Err(PolicyError::new("listed target root is not a directory"));
        }
        Ok(RootAdmission::Enter {
            context: ListedWalkerContext {
                lane,
                inner: selector.root(),
            },
            sides: Sides {
                source: need_source,
                target: target_is_dir,
            },
        })
    }

    fn names(&self, ctx: &Self::Context, parent: &Path, name: &OsStr, _presence: SidePresence, _early: EarlyHints) -> NameAdmission {
        let selector = &self.selectors[ctx.lane];
        let rel = join_rel(parent, Path::new(name));
        let rel_info = selector.relation(&ctx.inner, &rel);
        if rel_info.desired.is_some() || rel_info.owned_leaf.is_some() || rel_info.owned_directory.is_some() {
            NameAdmission::Observe
        } else {
            NameAdmission::Prune
        }
    }

    fn shape(&self, ctx: &Self::Context, input: ShapeInput<'_>) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        let selector = &self.selectors[ctx.lane];
        let target = &self.targets[ctx.lane];
        let rel = join_rel(input.parent_rel, Path::new(input.name));
        let relation = selector.relation(&ctx.inner, &rel);

        let src_obs = match input.source_kind {
            ObsSource::NotRequested => SelSource::NotRequested,
            ObsSource::Observed(Available::Absent) => SelSource::Absent,
            ObsSource::Observed(Available::Present(k)) => SelSource::Present(k),
            _ => SelSource::Absent,
        };
        let tgt_kind = input.target_kind.present();
        let shape = Shape {
            source: src_obs,
            target: tgt_kind,
        };

        let info = BatchInfo {
            source_root: self.source_root,
            target_root: target.binding.target(),
            relative: input.parent_rel,
            structural_root: false,
            purpose: if relation.desired.is_some() { Purpose::Copy } else { Purpose::Remove },
        };
        let candidate = DeclaredEntryCandidate {
            info,
            domain: SelectionDomain::Listed {
                desired: self.desired.id(),
                owned: target.owned.id(),
            },
            coordinate: Coordinate {
                parent: input.parent_rel,
                name: input.name,
                structural_root: false,
            },
            desired: relation.desired,
            shape,
            source_early: input.early.source,
            target_early: input.early.target,
            comparison: Comparison::NotAssessed,
        };

        let guard_demand = target.guard.demand(ListedCandidate {
            observed: DeclaredCandidate::Entry(candidate),
            intent: ctx.inner.intent,
            mode: Self::mode_of(&ctx.inner.mode),
            relation,
        });

        if relation.desired.is_none() && guard_demand.source != Demand::NONE {
            return Err(PolicyError::new("source demand for NotRequested declared input"));
        }

        let mut demands = guard_demand;

        // Add execution demands only for requested sides.
        match relation.desired {
            Some(DesiredInput::Leaf { .. }) => match src_obs.kind() {
                Some(Kind::File) => demands.source.attributes = true,
                Some(Kind::Symlink) => {
                    demands.source.literal_link = true;
                    if cfg!(windows) {
                        demands.source.attributes = true;
                    }
                }
                _ => {}
            },
            Some(DesiredInput::Directory { .. }) => {
                if src_obs.kind() == Some(Kind::Directory) {
                    demands.source.attributes = true;
                }
            }
            None => {}
        }

        if cfg!(windows) && tgt_kind == Some(Kind::Symlink) {
            demands.target.attributes = true;
        }

        // Only evaluate leaf comparison when `RefreshOwned(checks)` has compatible owned leaves.
        if let ListedIntent::RefreshOwned(checks) = ctx.inner.intent
            && matches!(relation.desired, Some(DesiredInput::Leaf { .. }))
            && relation.owned_leaf.is_some()
            && matches!((src_obs.kind(), tgt_kind), (Some(Kind::File), Some(Kind::File)) | (Some(Kind::Symlink), Some(Kind::Symlink)))
        {
            if ctx.inner.retained_attributes == RetainedAttributes::ManifestExecutable && tgt_kind == Some(Kind::File) {
                demands.target.attributes = true;
            }
            return Ok(ShapeDecision::compare(ComparisonRecipe::stat(checks), demands));
        }

        Ok(ShapeDecision {
            assessment: Assessment::Omit,
            demands,
            default_descent: None,
        })
    }
}

/// Build the union `DirectoryInput::Manifest` map across `desired` and all lanes' `owned` sets.
fn build_manifest<G: ListedGuard>(desired: &PreparedLeafList, targets: &[ListedTarget<'_, G>]) -> DirectoryInput {
    // Map directory relative path -> (name -> source_requested)
    let mut dirs: BTreeMap<PathBuf, BTreeMap<Vec<u8>, (OsString, bool)>> = BTreeMap::new();
    dirs.entry(PathBuf::new()).or_default();

    for node in &desired.index.nodes {
        if node.leaf.is_some() {
            continue;
        }
        let dir_map = dirs.entry(node.relative.clone()).or_default();
        for (name, _) in &node.children {
            dir_map
                .entry(name.as_encoded_bytes().to_vec())
                .and_modify(|(_, src_req)| *src_req = true)
                .or_insert_with(|| (name.clone(), true));
        }
    }

    for target in targets {
        if target.intent == ListedIntent::CreateAbsent {
            continue;
        }
        for node in &target.owned.index.nodes {
            if node.leaf.is_some() {
                continue;
            }
            let dir_map = dirs.entry(node.relative.clone()).or_default();
            for (name, _) in &node.children {
                dir_map
                    .entry(name.as_encoded_bytes().to_vec())
                    .or_insert_with(|| (name.clone(), false));
            }
        }
    }

    let manifest = dirs
        .into_iter()
        .map(|(rel, entries)| {
            let list = entries
                .into_values()
                .map(|(name, source_requested)| DeclaredEntry {
                    name,
                    source_requested,
                    target_requested: true,
                })
                .collect();
            (rel, DeclaredDirectory::Exact(list))
        })
        .collect();

    DirectoryInput::Manifest(manifest)
}

/// Entry point replacing the retired standalone recursive `listed/runner.rs`.
pub(super) fn run<G: ListedGuard>(
    source: &SourceSession,
    desired: &PreparedLeafList,
    targets: &[ListedTarget<'_, G>],
) -> Result<ListedReport, crate::coordinated::Error> {
    use crate::coordinated::Error;

    // Structural request errors refuse atomically before any route/guard/I/O.
    for (i, target) in targets.iter().enumerate() {
        if target.binding.source() != source.root() {
            return Err(Error::InvalidState("listed source binding differs from source generation"));
        }
        if target.id.0.is_empty() || targets[..i].iter().any(|t| t.id == target.id) {
            return Err(Error::InvalidState("listed target IDs must be nonempty and distinct"));
        }
        for prior in &targets[..i] {
            if prior.binding.target().starts_with(target.binding.target()) || target.binding.target().starts_with(prior.binding.target()) {
                return Err(Error::InvalidState("listed target roots overlap"));
            }
        }
    }

    let selectors: Vec<Selector<'_, G>> = targets.iter().map(|t| Selector::new(desired, t)).collect();
    let mut lane_states: Vec<LaneState<'_, G>> = targets
        .iter()
        .map(|target| LaneState {
            selector: Selector::new(desired, target),
            retired: HashSet::new(),
            planned: 0,
            installed: 0,
            retained: 0,
            retained_permissions_set: 0,
            policy: crate::Policy::default(),
            result: Ok(Progress::default()),
            failed: false,
        })
        .collect();

    let manifest = build_manifest(desired, targets);
    let policy = ListedObservationPolicy {
        desired,
        targets,
        selectors: &selectors,
        source_root: source.root(),
    };

    let walker_specs: Vec<LaneSpec<Option<ListedFrame>, ()>> = targets
        .iter()
        .map(|target| {
            let output = target.binding.target().to_path_buf();
            let frame = ListedFrame {
                scope: DirectoryScope::new(&output, std::iter::empty()),
                output,
                inside_private: false,
                local_progress: Ok(Progress::default()),
                local_installed: 0,
                kind: ListedFrameKind::Root {
                    root_parent: None,
                    root_donor: None,
                },
            };
            LaneSpec::with_state(target.binding.target(), Some(frame), ())
        })
        .collect();

    let epoch = InspectionEpoch::new();
    #[cfg(feature = "route-experiment")]
    let epoch = epoch.with_route_role("listed-effect");

    let mut walker = Walker::bind_roots_with_config(
        policy,
        source.root(),
        walker_specs,
        WalkerConfig {
            input: manifest,
            resources: Some(Arc::new(source.resources().clone())),
            ..WalkerConfig::default()
        },
    )
    .map_err(|e| Error::Binding(Box::new(Failure::io("bind listed walker", source.root(), std::io::Error::other(e)))))?;

    // Track per-frame staged progress for nested subtrees inside an `ExpandStage`
    // using an explicit per-lane private depth counter so inner created dirs fold into `Expand`.
    while let Some(step) = walker
        .next_step()
        .map_err(|e| Error::Binding(Box::new(Failure::io("step listed walker", source.root(), std::io::Error::other(e)))))?
    {
        match step {
            Step::Group(mut visit) => {
                let rel = visit.relative().to_path_buf();
                let participating = visit.participating_lanes();
                let mut plan = CommitPlan::default();

                for lane_id in participating {
                    let state = &mut lane_states[lane_id];
                    let target = &targets[lane_id];

                    // Phase 1: Validate route guards + ALL entries in this directory BEFORE any effect!
                    let (sides, validation) = {
                        let obs = visit.lane(lane_id).expect("participating lane");
                        let ctx = obs.context().inner.clone();
                        let sides = obs.sides();
                        let val = validate_and_lower_group(&obs, &ctx, sides, &rel, source.root(), desired, target, &state.selector, &epoch);
                        (sides, val)
                    };
                    let validated = match validation {
                        Ok(entries) => entries,
                        Err(failure) => {
                            let msg = failure.to_string();
                            state.record_failure(failure);
                            visit.fail_lane(lane_id, LaneError::new("validate_listed", &rel, msg), 0);
                            continue;
                        }
                    };
                    let frame = visit.lane_state_mut(lane_id).expect("lane state").as_mut().expect("frame");

                    // Reserve observed entry names on the frame's `DirectoryScope`.
                    frame.scope.reserve_names(validated.iter().map(|e| e.name.as_os_str()));

                    // Credit planned/policy counts & retire absent owned entries (matching legacy semantics).
                    for v in &validated {
                        state.planned += u64::from(is_planned_action(&v.choice.action));
                        if v.choice.action == Action::PreserveTree && v.target_kind.is_some() {
                            state.policy.retained += 1;
                        }
                        if v.target_kind.is_none() {
                            if let Some(leaf) = v.relation.owned_leaf {
                                state.retire_leaf(leaf);
                            }
                            if let Some(node) = v.relation.owned_directory {
                                state.retire_node(node);
                            }
                        }
                    }

                    // If root target does not exist yet and desired is non-empty, create root dir now
                    // (ONLY after whole root batch validation succeeded!).
                    let mut effect_err: Option<Failure> = None;
                    if rel.as_os_str().is_empty() && !desired.is_empty() && !sides.target {
                        match create_absent_root(frame, source.root(), &epoch) {
                            Ok(progress) => {
                                state.record_result(Ok(progress));
                            }
                            Err(failure) => {
                                effect_err = Some(failure);
                            }
                        }
                    }

                    // Phase 2: Execute immediate leaf effects and open child frames.
                    let mut child_descents: Vec<ChildChoice<ListedWalkerContext, Option<ListedFrame>, ()>> = Vec::new();
                    if effect_err.is_none() {
                        for (slot_idx, v) in validated.into_iter().enumerate() {
                            let entry_rel = join_rel(&rel, Path::new(&v.name));
                            let output = frame.output.join(&v.name);
                            let from = source.root().join(&entry_rel);
                            let slot = SlotId(slot_idx);

                            let res: Result<(), Failure> = match v.choice.action {
                                Action::KeepLeaf => {
                                    if target.retained_attributes == RetainedAttributes::ManifestExecutable
                                        && let Some(DesiredInput::Leaf {
                                            expected:
                                                LeafExpectation::Exact {
                                                    executable: Some(executable), ..
                                                },
                                            ..
                                        }) = v.relation.desired
                                    {
                                        let target_meta = v
                                            .target_meta
                                            .as_deref()
                                            .expect("compatible regular comparison requires target attributes");
                                        match kernel::conform_retained_executable(&output, target_meta, executable, kernel::Phases::NONE) {
                                            Ok(changed) => {
                                                state.retained_permissions_set += u64::from(changed);
                                            }
                                            Err(f) => {
                                                effect_err = Some(f);
                                                break;
                                            }
                                        }
                                    }
                                    state.retained += 1;
                                    Ok(())
                                }
                                Action::ConfirmAbsent | Action::PreserveTree => Ok(()),
                                Action::InstallLeaf => (|| {
                                    let staged = frame.scope.stage_slot(slot, &output, &epoch)?;
                                    let src_facts = build_side_facts(
                                        v.source_kind.unwrap(),
                                        v.source_early,
                                        v.source_meta.as_deref(),
                                        v.source_link.as_deref(),
                                    );
                                    let leaf = kernel::prepare_leaf(
                                        &from,
                                        src_facts,
                                        &staged,
                                        &output,
                                        target.binding.copy_policy(),
                                        target.binding.postcheck(),
                                        kernel::Phases::NONE,
                                    )?;
                                    let dest = BoundDestination::new(&output, &frame.scope, v.choice.install.unwrap().destination, v.target_kind)?;
                                    let progress = kernel::publish_leaf(leaf, &staged, &dest, &epoch)?;
                                    frame.add_local_progress(state, Ok(progress));
                                    frame.add_local_installed(state, 1);
                                    Ok(())
                                })(),
                                Action::RemoveLeaf => (|| {
                                    frame.scope.ensure_writable(&epoch)?;
                                    let progress = kernel::remove_leaf_kind(&output, v.target_kind.unwrap(), v.target_meta.as_deref(), &epoch)?;
                                    frame.add_local_progress(state, Ok(progress));
                                    if let Some(RemovalAuthority::OwnedLeaf { leaf, .. }) = v.choice.removal {
                                        state.retire_leaf(leaf);
                                    }
                                    Ok(())
                                })(),
                                Action::Directory {
                                    container: Container::Keep, ..
                                } => {
                                    let child_ctx = v.choice.interior.unwrap().context;
                                    let child_sides = Sides {
                                        source: v.relation.desired.is_some(),
                                        target: true,
                                    };
                                    let child_frame = ListedFrame {
                                        scope: DirectoryScope::new(&output, std::iter::empty()),
                                        output,
                                        inside_private: frame.inside_private,
                                        local_progress: Ok(Progress::default()),
                                        local_installed: 0,
                                        kind: ListedFrameKind::Keep,
                                    };
                                    child_descents.push(ChildChoice {
                                        name: v.name,
                                        sides: child_sides,
                                        context: ListedWalkerContext {
                                            lane: lane_id,
                                            inner: child_ctx,
                                        },
                                        state: Some(child_frame),
                                        acc: (),
                                    });
                                    Ok(())
                                }
                                Action::Directory {
                                    container: Container::Create, ..
                                } => (|| {
                                    let donor = v.source_meta.as_deref().unwrap().permissions();
                                    frame.scope.ensure_writable(&epoch)?;
                                    let child_scope = DirectoryScope::new(&output, std::iter::empty());
                                    kernel::create_directory(&child_scope, &epoch)?;
                                    frame.add_local_progress(
                                        state,
                                        Ok(Progress {
                                            directories_created: 1,
                                            ..Progress::default()
                                        }),
                                    );
                                    if let Err(failure) = child_scope.ensure_writable(&epoch) {
                                        let finished = child_scope.finish(Err(failure), DirectoryEnd::Created { donor }, false, &epoch);
                                        frame.add_local_progress(state, finished);
                                        return Ok(());
                                    }
                                    let child_ctx = v.choice.interior.unwrap().context;
                                    let child_frame = ListedFrame {
                                        scope: child_scope,
                                        output,
                                        inside_private: frame.inside_private,
                                        local_progress: Ok(Progress::default()),
                                        local_installed: 0,
                                        kind: ListedFrameKind::Created { donor },
                                    };
                                    child_descents.push(ChildChoice {
                                        name: v.name,
                                        sides: Sides::SOURCE_ONLY,
                                        context: ListedWalkerContext {
                                            lane: lane_id,
                                            inner: child_ctx,
                                        },
                                        state: Some(child_frame),
                                        acc: (),
                                    });
                                    Ok(())
                                })(),
                                Action::ReplaceWithDirectory { .. } => (|| {
                                    let donor = v.source_meta.as_deref().unwrap().permissions();
                                    let staged = frame.scope.stage_slot(slot, &output, &epoch)?;
                                    let child_scope = DirectoryScope::new(staged.path(), std::iter::empty());
                                    kernel::create_directory(&child_scope, &epoch)?;
                                    if let Err(failure) = child_scope.ensure_writable(&epoch) {
                                        let finished =
                                            kernel::discard_private(child_scope.finish(Err(failure), DirectoryEnd::Created { donor }, false, &epoch));
                                        state.record_result(finished);
                                        return Ok(());
                                    }
                                    let Some(RemovalAuthority::OwnedLeaf { leaf, .. }) = v.choice.removal else {
                                        unreachable!("bound expansion authority");
                                    };
                                    let child_ctx = v.choice.interior.unwrap().context;
                                    let stage_output = staged.path().to_path_buf();
                                    let child_frame = ListedFrame {
                                        scope: child_scope,
                                        output: stage_output,
                                        inside_private: true,
                                        local_progress: Ok(Progress::default()),
                                        local_installed: 0,
                                        kind: ListedFrameKind::Expand {
                                            slot: staged,
                                            old_kind: v.target_kind.unwrap(),
                                            old_attributes: v.target_meta.as_deref().cloned().map(Box::new),
                                            old_leaf: leaf,
                                            donor,
                                        },
                                    };
                                    child_descents.push(ChildChoice {
                                        name: v.name,
                                        sides: Sides::SOURCE_ONLY,
                                        context: ListedWalkerContext {
                                            lane: lane_id,
                                            inner: child_ctx,
                                        },
                                        state: Some(child_frame),
                                        acc: (),
                                    });
                                    Ok(())
                                })(),
                                Action::ReplaceWithLeaf => (|| {
                                    let coupled_ctx = v.choice.interior.unwrap().context;
                                    // 1. Bounded read-only preflight on `Walker` (`DirectoryInput::TargetCensus`).
                                    listed_collapse_preflight_on_walker(
                                        &entry_rel,
                                        &output,
                                        &coupled_ctx,
                                        source.root(),
                                        desired,
                                        target,
                                        &state.selector,
                                    )?;
                                    // 2. Stage replacement leaf in parent arena slot.
                                    let staged = frame.scope.stage_slot(slot, &output, &epoch)?;
                                    let src_facts = build_side_facts(
                                        v.source_kind.unwrap(),
                                        v.source_early,
                                        v.source_meta.as_deref(),
                                        v.source_link.as_deref(),
                                    );
                                    let leaf = kernel::prepare_leaf(
                                        &from,
                                        src_facts,
                                        &staged,
                                        &output,
                                        target.binding.copy_policy(),
                                        target.binding.postcheck(),
                                        kernel::Phases::NONE,
                                    )?;
                                    // 3. Bottom-up removal on `Walker` (`DirectoryInput::TargetCensus`).
                                    let removed = listed_collapse_remove_on_walker(
                                        &entry_rel,
                                        &output,
                                        &coupled_ctx,
                                        source.root(),
                                        desired,
                                        target,
                                        state,
                                        &frame.scope,
                                        &epoch,
                                    );
                                    frame.add_local_progress(state, removed);
                                    if state.failed {
                                        return Ok(());
                                    }
                                    // 4. Publish staged replacement leaf into cleared destination.
                                    let mut dest = BoundDestination::new(&output, &frame.scope, v.choice.install.unwrap().destination, v.target_kind)?;
                                    dest.cleared();
                                    let published = kernel::publish_leaf(leaf, &staged, &dest, &epoch)?;
                                    frame.add_local_progress(state, Ok(published));
                                    state.installed += 1;
                                    Ok(())
                                })(),
                                _ => Err(Failure::invalid(
                                    "dispatch listed batch",
                                    &entry_rel,
                                    "unreachable action after listed lowering",
                                )),
                            };

                            if let Err(failure) = res {
                                effect_err = Some(failure);
                                break;
                            }
                            if state.failed {
                                break;
                            }
                        }
                    }

                    // Handle failure inside this group: clean up any local not-yet-committed child frames!
                    if let Some(failure) = effect_err {
                        let msg = failure.to_string();
                        state.record_failure(failure);
                        for mut child in child_descents.into_iter().rev() {
                            if let Some(cf) = child.state.take() {
                                cleanup_listed_frame(cf, state, &epoch);
                            }
                        }
                        visit.fail_lane(lane_id, LaneError::new("apply_listed", &rel, msg), 0);
                    } else if state.failed {
                        for mut child in child_descents.into_iter().rev() {
                            if let Some(cf) = child.state.take() {
                                cleanup_listed_frame(cf, state, &epoch);
                            }
                        }
                        visit.fail_lane(lane_id, LaneError::new("apply_listed", &rel, "listed effect failed"), 0);
                    } else {
                        plan.lanes.push(LaneCommit {
                            lane: lane_id,
                            child_descents,
                            extra_pruned_children: 0,
                        });
                    }
                }

                visit.commit(plan);
            }

            Step::Finish(mut finish) => {
                let lane_id = finish.lane;
                let rel = finish.relative.clone();
                let state = &mut lane_states[lane_id];
                let Some(frame) = finish.state.take() else {
                    continue;
                };

                match frame.kind {
                    ListedFrameKind::Root { root_parent, root_donor } => {
                        let end = root_donor.map_or(DirectoryEnd::Retained, |donor| DirectoryEnd::Created { donor });
                        let mut res = frame.scope.finish(Ok(Progress::default()), end, !state.failed, &epoch);
                        if let Some(parent) = root_parent {
                            let ok = res.is_ok();
                            res = parent.finish(res, DirectoryEnd::Retained, ok, &epoch);
                        }
                        if let Err(f) = res {
                            let msg = f.to_string();
                            state.record_failure(f);
                            finish.fail_finalization(LaneError::new("finish_listed_root", &rel, msg), 0);
                        } else if let Ok(p) = res {
                            state.record_result(Ok(p));
                        }
                    }
                    ListedFrameKind::Keep => {
                        let res = frame.scope.finish(frame.local_progress, DirectoryEnd::Retained, !state.failed, &epoch);
                        if let Err(f) = res {
                            let res = if frame.inside_private { kernel::discard_private(Err(f)) } else { Err(f) };
                            let msg = res.as_ref().unwrap_err().to_string();
                            state.record_result(res);
                            finish.fail_finalization(LaneError::new("finish_listed_dir", &rel, msg), 0);
                        } else if let Ok(p) = res {
                            if let Some(Some(parent)) = finish.parent_state.as_deref_mut() {
                                parent.add_local_progress(state, Ok(p));
                                parent.add_local_installed(state, frame.local_installed);
                            } else {
                                state.record_result(Ok(p));
                                state.installed += frame.local_installed;
                            }
                        }
                    }
                    ListedFrameKind::Created { donor } => {
                        let res = frame
                            .scope
                            .finish(frame.local_progress, DirectoryEnd::Created { donor }, !state.failed, &epoch);
                        if let Err(f) = res {
                            let res = if frame.inside_private { kernel::discard_private(Err(f)) } else { Err(f) };
                            let msg = res.as_ref().unwrap_err().to_string();
                            state.record_result(res);
                            finish.fail_finalization(LaneError::new("finish_listed_created", &rel, msg), 0);
                        } else if let Ok(p) = res {
                            if let Some(Some(parent)) = finish.parent_state.as_deref_mut() {
                                parent.add_local_progress(state, Ok(p));
                                parent.add_local_installed(state, frame.local_installed);
                            } else {
                                state.record_result(Ok(p));
                                state.installed += frame.local_installed;
                            }
                        }
                    }
                    ListedFrameKind::Expand {
                        slot,
                        old_kind,
                        old_attributes,
                        old_leaf,
                        donor,
                    } => {
                        let staged_installed = frame.local_installed;
                        // Finalize staged directory first.
                        let fin = frame
                            .scope
                            .finish(frame.local_progress, DirectoryEnd::Created { donor }, !state.failed, &epoch);
                        match fin {
                            Ok(mut staged_done) => {
                                let parent = finish
                                    .parent_state
                                    .as_deref_mut()
                                    .and_then(Option::as_mut)
                                    .expect("expand has parent frame");
                                let to = targets[lane_id].binding.target().join(&rel);
                                let pub_res: Result<(), Failure> = (|| {
                                    parent.scope.ensure_writable(&epoch)?;
                                    let removed = kernel::remove_leaf_kind(&to, old_kind, old_attributes.as_deref(), &epoch)?;
                                    state.record_result(Ok(removed));
                                    state.retire_leaf(old_leaf);
                                    let mut dest = BoundDestination::new(&to, &parent.scope, DestinationGrant::ReplaceLeaf, Some(old_kind))?;
                                    dest.cleared();
                                    kernel::publish(&slot, &dest, &epoch)?;
                                    Ok(())
                                })();
                                match pub_res {
                                    Ok(()) => {
                                        staged_done.directories_created += 1;
                                        state.installed += staged_installed;
                                        state.record_result(Ok(staged_done));
                                    }
                                    Err(f) => {
                                        let msg = f.to_string();
                                        state.record_failure(f);
                                        finish.fail_finalization(LaneError::new("publish_listed_expand", &rel, msg), 0);
                                    }
                                }
                            }
                            Err(f) => {
                                let discarded = kernel::discard_private(Err(f));
                                let msg = discarded.as_ref().unwrap_err().to_string();
                                state.record_result(discarded);
                                finish.fail_finalization(LaneError::new("finish_listed_expand", &rel, msg), 0);
                            }
                        }
                    }
                }
            }

            Step::Cleanup(mut cleanup) => {
                let lane_id = cleanup.lane;
                let state = &mut lane_states[lane_id];
                if let Some(frame) = cleanup.state.take() {
                    cleanup_listed_frame(frame, state, &epoch);
                }
                cleanup.finish(None, None);
            }
        }
    }

    // Credit exact physical donor observation counts to `SourceSession::diagnostics().declared`.
    let obs_counts = walker.metrics().observation;
    source.record_declared_metrics(
        obs_counts.donor_listings,
        obs_counts.donor_metadata_acquisitions,
        obs_counts.donor_link_acquisitions,
    );

    let outcomes = lane_states
        .into_iter()
        .map(|lane| {
            let mut result = lane.result;
            let owned_obsolete = if lane.selector.target.intent == ListedIntent::CreateAbsent {
                0
            } else {
                lane.selector.target.owned.paths().filter(|p| desired.index.exact_leaf(p).is_none()).count() as u64
            };
            let mut coverage = ManifestCoverage {
                desired: desired.len() as u64,
                installed: lane.installed,
                retained: lane.retained,
                owned_obsolete,
                owned_retired: lane.retired.len() as u64,
                complete: false,
            };
            if result.is_ok() && (coverage.installed + coverage.retained != coverage.desired || coverage.owned_retired != coverage.owned_obsolete) {
                let missing = Failure::invalid(
                    "finish listed coverage",
                    lane.selector.target.binding.target(),
                    "manifest obligations did not all complete",
                );
                result = merge([result, Err(missing)]);
            }
            coverage.complete =
                result.is_ok() && coverage.installed + coverage.retained == coverage.desired && coverage.owned_retired == coverage.owned_obsolete;
            let mut policy = lane.policy;
            policy.satisfied = coverage.complete;
            let outcome = match result {
                Ok(completed) => Ok(Report {
                    planned: lane.planned,
                    completed,
                    policy,
                    observed: None,
                }),
                Err(mut failure) => {
                    failure.planned += lane.planned;
                    *failure.policy += policy;
                    Err(failure)
                }
            };
            ListedOutcome {
                id: lane.selector.target.id.clone(),
                coverage,
                retained_permissions_set: lane.retained_permissions_set,
                outcome,
            }
        })
        .collect();

    Ok(ListedReport { outcomes })
}

fn cleanup_listed_frame<G: ListedGuard>(frame: ListedFrame, state: &mut LaneState<'_, G>, epoch: &InspectionEpoch) {
    match frame.kind {
        ListedFrameKind::Root { root_parent, root_donor } => {
            let end = root_donor.map_or(DirectoryEnd::Retained, |donor| DirectoryEnd::Created { donor });
            let mut res = frame.scope.finish(Ok(Progress::default()), end, false, epoch);
            if let Some(parent) = root_parent {
                let ok = res.is_ok();
                res = parent.finish(res, DirectoryEnd::Retained, ok, epoch);
            }
            state.record_result(res);
        }
        ListedFrameKind::Keep => {
            let res = frame.scope.finish(Ok(Progress::default()), DirectoryEnd::Retained, false, epoch);
            if frame.inside_private {
                let _ = kernel::discard_private(res);
            } else {
                state.record_result(res);
            }
        }
        ListedFrameKind::Created { donor } => {
            let res = frame.scope.finish(Ok(Progress::default()), DirectoryEnd::Created { donor }, false, epoch);
            if frame.inside_private {
                let _ = kernel::discard_private(res);
            } else {
                state.record_result(res);
            }
        }
        ListedFrameKind::Expand { donor, .. } => {
            let res = kernel::discard_private(frame.scope.finish(Ok(Progress::default()), DirectoryEnd::Created { donor }, false, epoch));
            if let Err(f) = res {
                state.record_failure(f);
            }
        }
    }
}

fn create_absent_root(frame: &mut ListedFrame, source_root: &Path, epoch: &InspectionEpoch) -> Result<Progress, Failure> {
    let donor = kernel::route(epoch, source_root)?.permissions();
    let parent_dir = frame
        .output
        .parent()
        .ok_or_else(|| Failure::invalid("create listed root", &frame.output, "target root has no parent"))?;
    let parent_scope = DirectoryScope::new(parent_dir, std::iter::empty());
    parent_scope.ensure_writable(epoch)?;
    if let ListedFrameKind::Root { root_parent, .. } = &mut frame.kind {
        *root_parent = Some(parent_scope);
    }
    kernel::create_directory(&frame.scope, epoch)?;
    if let ListedFrameKind::Root { root_donor, .. } = &mut frame.kind {
        *root_donor = Some(donor);
    }
    frame.scope.ensure_writable(epoch)?;
    Ok(Progress {
        directories_created: 1,
        ..Progress::default()
    })
}

struct ValidatedEntry {
    name: OsString,
    relation: super::ListedRelation,
    choice: diff_dirs_tree_inspect::DeclaredChoice<Context>,
    source_kind: Option<Kind>,
    target_kind: Option<Kind>,
    source_early: Option<EarlyFacts>,
    source_meta: Option<Arc<Metadata>>,
    target_meta: Option<Arc<Metadata>>,
    source_link: Option<PathBuf>,
}

#[allow(clippy::too_many_arguments)]
fn validate_and_lower_group<G: ListedGuard>(
    obs: &diff_dirs_tree_inspect::observation::ObservedLane<'_, ListedWalkerContext>,
    ctx: &Context,
    sides: Sides,
    rel: &Path,
    source_root: &Path,
    desired: &PreparedLeafList,
    target: &ListedTarget<'_, G>,
    selector: &Selector<'_, G>,
    epoch: &InspectionEpoch,
) -> Result<Vec<ValidatedEntry>, Failure> {
    let domain = SelectionDomain::Listed {
        desired: desired.id(),
        owned: target.owned.id(),
    };
    let listed_mode = match ctx.mode {
        Mode::Declared => ListedMode::Declared,
        Mode::Prepare => ListedMode::DesiredPreparation,
        Mode::Coupled { .. } => ListedMode::CoupledRemoval,
    };

    // Route-level guard checks (for CheckedListedGuard / seed_leaves).
    let route_info = BatchInfo {
        source_root,
        target_root: target.binding.target(),
        relative: rel,
        structural_root: false,
        purpose: if sides.source { Purpose::Copy } else { Purpose::Remove },
    };
    let route_relation = selector.relation(ctx, rel);
    for (present, side, abs) in [
        (sides.source, Side::Original, join_rel(source_root, rel)),
        (sides.target, Side::Target, join_rel(target.binding.target(), rel)),
    ] {
        if !present {
            continue;
        }
        let route_cand = DeclaredCandidate::Route(DeclaredRouteCandidate {
            info: route_info,
            side,
            relative: rel,
            kind: Kind::Directory,
        });
        let listed_cand = ListedCandidate {
            observed: route_cand,
            intent: ctx.intent,
            mode: listed_mode,
            relation: route_relation,
        };
        let demand = target.guard.demand(listed_cand);
        let need_attr = if side == Side::Original {
            demand.source.attributes
        } else {
            demand.target.attributes
        };
        let meta = if need_attr {
            Some(kernel::route(epoch, &abs)?)
        } else {
            None
        };
        let side_facts = meta.as_deref().map(|m| SideFacts {
            early: EarlyFacts::from_root_metadata(m),
            kind: Kind::Directory,
            origin: FactOrigin::AcquiredMetadata,
            attributes: diff_dirs_tree_inspect::Available::Known(m),
            literal_link: diff_dirs_tree_inspect::Available::NotRequested,
            comparison: diff_dirs_tree_inspect::Available::NotRequested,
        });
        let facts = EntryFacts {
            source: (side == Side::Original).then_some(side_facts).flatten(),
            target: (side == Side::Target).then_some(side_facts).flatten(),
            paired_comparison: diff_dirs_tree_inspect::Available::NotRequested,
            terminal_comparison: diff_dirs_tree_inspect::Available::NotRequested,
        };
        target
            .guard
            .check(listed_cand, facts)
            .map_err(|source| Failure::checked(diff_dirs_tree_inspect::Error::Refused { path: abs, source }))?;
    }

    let mut out = Vec::with_capacity(obs.len());
    for idx in 0..obs.len() {
        let entry = obs.entry(idx);
        let entry_rel = join_rel(rel, Path::new(entry.name));
        let relation = selector.relation(ctx, &entry_rel);

        let src_kind = match entry.source {
            ObsSource::NotRequested => SelSource::NotRequested,
            ObsSource::Observed(None) => SelSource::Absent,
            ObsSource::Observed(Some(s)) => match s.kind {
                Available::Present(k) => SelSource::Present(k),
                _ => SelSource::Absent,
            },
        };
        let tgt_kind = entry.target.and_then(|t| t.kind.present());

        let source_meta = match entry.source {
            ObsSource::Observed(Some(s)) => s.attributes.present().map(|m| Arc::new(m.clone())),
            _ => None,
        };
        let target_meta = entry.target.and_then(|t| t.attributes.present()).map(|m| Arc::new(m.clone()));
        let source_link = match entry.source {
            ObsSource::Observed(Some(s)) => s.literal_link.present().map(Path::to_path_buf),
            _ => None,
        };
        let target_link = entry.target.and_then(|t| t.literal_link.present()).map(Path::to_path_buf);

        // Enforce exact desired-leaf / desired-directory expectations BEFORE any effect!
        let src_abs = source_root.join(&entry_rel);
        match relation.desired {
            Some(DesiredInput::Leaf { expected, .. }) => {
                let Some(sk) = src_kind.kind() else {
                    return Err(Failure::invalid("validate desired leaf", &src_abs, "desired source leaf is absent"));
                };
                if !sk.is_leaf() {
                    return Err(Failure::invalid(
                        "validate desired leaf",
                        &src_abs,
                        "desired source leaf is not a supported leaf",
                    ));
                }
                if let LeafExpectation::Exact { kind, executable } = expected {
                    let expected_k = match kind {
                        LeafKind::RegularFile => Kind::File,
                        LeafKind::Symlink => Kind::Symlink,
                    };
                    if sk != expected_k {
                        return Err(Failure::invalid(
                            "validate desired leaf",
                            &src_abs,
                            "desired source leaf kind differs from manifest expectation",
                        ));
                    }
                    if let Some(req_exec) = executable {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let actual_exec = source_meta
                                .as_deref()
                                .ok_or_else(|| Failure::invalid("validate desired leaf", &src_abs, "missing source attributes"))?
                                .permissions()
                                .mode()
                                & 0o111
                                != 0;
                            if actual_exec != req_exec {
                                return Err(Failure::invalid(
                                    "validate desired leaf",
                                    &src_abs,
                                    "desired source executable mode differs from manifest expectation",
                                ));
                            }
                        }
                        #[cfg(not(unix))]
                        {
                            let _ = req_exec;
                            return Err(Failure::invalid(
                                "validate desired leaf",
                                &src_abs,
                                "Unix executable expectation unsupported",
                            ));
                        }
                    }
                }
            }
            Some(DesiredInput::Directory { .. }) => {
                if src_kind.kind() != Some(Kind::Directory) {
                    return Err(Failure::invalid(
                        "validate desired directory",
                        &src_abs,
                        "desired source routing directory is missing or not a directory",
                    ));
                }
            }
            None => {}
        }

        let info = BatchInfo {
            source_root,
            target_root: target.binding.target(),
            relative: rel,
            structural_root: false,
            purpose: if relation.desired.is_some() { Purpose::Copy } else { Purpose::Remove },
        };
        let shape = Shape {
            source: src_kind,
            target: tgt_kind,
        };
        let entry_cand = DeclaredEntryCandidate {
            info,
            domain,
            coordinate: Coordinate {
                parent: rel,
                name: entry.name,
                structural_root: false,
            },
            desired: relation.desired,
            shape,
            source_early: match entry.source {
                ObsSource::Observed(Some(s)) => s.early,
                _ => None,
            },
            target_early: entry.target.and_then(|t| t.early),
            comparison: if entry.omitted { Comparison::NotAssessed } else { entry.comparison },
        };

        let listed_cand = ListedCandidate {
            observed: DeclaredCandidate::Entry(entry_cand),
            intent: ctx.intent,
            mode: listed_mode,
            relation,
        };
        let guard_demand = target.guard.demand(listed_cand);
        let facts = EntryFacts {
            source: src_kind.kind().and_then(|k| {
                let early = entry_cand
                    .source_early
                    .or_else(|| source_meta.as_deref().map(EarlyFacts::from_acquired_metadata))?;
                Some(SideFacts {
                    early,
                    kind: k,
                    origin: FactOrigin::AcquiredMetadata,
                    attributes: if guard_demand.source.attributes {
                        source_meta
                            .as_deref()
                            .map_or(diff_dirs_tree_inspect::Available::NotRequested, diff_dirs_tree_inspect::Available::Known)
                    } else {
                        diff_dirs_tree_inspect::Available::NotRequested
                    },
                    literal_link: if guard_demand.source.literal_link {
                        source_link
                            .as_deref()
                            .map_or(diff_dirs_tree_inspect::Available::NotRequested, diff_dirs_tree_inspect::Available::Known)
                    } else {
                        diff_dirs_tree_inspect::Available::NotRequested
                    },
                    comparison: diff_dirs_tree_inspect::Available::NotRequested,
                })
            }),
            target: tgt_kind.and_then(|k| {
                let early = entry_cand
                    .target_early
                    .or_else(|| target_meta.as_deref().map(EarlyFacts::from_acquired_metadata))?;
                Some(SideFacts {
                    early,
                    kind: k,
                    origin: FactOrigin::AcquiredMetadata,
                    attributes: if guard_demand.target.attributes {
                        target_meta
                            .as_deref()
                            .map_or(diff_dirs_tree_inspect::Available::NotRequested, diff_dirs_tree_inspect::Available::Known)
                    } else {
                        diff_dirs_tree_inspect::Available::NotRequested
                    },
                    literal_link: if guard_demand.target.literal_link {
                        target_link
                            .as_deref()
                            .map_or(diff_dirs_tree_inspect::Available::NotRequested, diff_dirs_tree_inspect::Available::Known)
                    } else {
                        diff_dirs_tree_inspect::Available::NotRequested
                    },
                    comparison: diff_dirs_tree_inspect::Available::NotRequested,
                })
            }),
            paired_comparison: diff_dirs_tree_inspect::Available::NotRequested,
            terminal_comparison: diff_dirs_tree_inspect::Available::NotRequested,
        };

        target.guard.check(listed_cand, facts).map_err(|source| {
            Failure::checked(diff_dirs_tree_inspect::Error::Refused {
                path: target.binding.target().join(&entry_rel),
                source,
            })
        })?;

        let choice = selector.lower(ctx, entry_cand).map_err(|source| {
            Failure::checked(diff_dirs_tree_inspect::Error::Refused {
                path: target.binding.target().join(&entry_rel),
                source,
            })
        })?;

        // Check required execution inputs before applying any effect in this directory.
        if matches!(choice.action, Action::InstallLeaf | Action::ReplaceWithLeaf) && src_kind.kind() == Some(Kind::File) {
            source_meta
                .as_deref()
                .ok_or_else(|| Failure::invalid("require execution inputs", &entry_rel, "missing donor attributes"))?
                .modified()
                .map_err(|e| Failure::io("read source mtime", &source_root.join(&entry_rel), e))?;
        }

        out.push(ValidatedEntry {
            name: entry.name.to_os_string(),
            relation,
            choice,
            source_kind: src_kind.kind(),
            target_kind: tgt_kind,
            source_early: entry_cand.source_early,
            source_meta,
            target_meta,
            source_link,
        });
    }

    Ok(out)
}

/// `ObservationPolicy` for listed `Collapse` (`DirectoryInput::TargetCensus`, 0 donor syscalls).
struct ListedCensusPolicy<'a, G: ListedGuard> {
    base_rel: PathBuf,
    initial_ctx: Context,
    source_root: &'a Path,
    desired: &'a PreparedLeafList,
    target: &'a ListedTarget<'a, G>,
    selector: &'a Selector<'a, G>,
}

impl<G: ListedGuard> ObservationPolicy for ListedCensusPolicy<'_, G> {
    type Context = Context;

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<Self::Context>, PolicyError> {
        if root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new("coupled removal root is not a directory"));
        }
        Ok(RootAdmission::Enter {
            context: self.initial_ctx.clone(),
            sides: Sides::TARGET_ONLY,
        })
    }

    fn shape(&self, ctx: &Self::Context, input: ShapeInput<'_>) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        let full_parent = join_rel(&self.base_rel, input.parent_rel);
        let full_rel = join_rel(&full_parent, Path::new(input.name));
        let relation = self.selector.relation(ctx, &full_rel);
        let tgt_kind = input.target_kind.present();

        let info = BatchInfo {
            source_root: self.source_root,
            target_root: self.target.binding.target(),
            relative: &full_parent,
            structural_root: false,
            purpose: Purpose::Remove,
        };
        let entry_cand = DeclaredEntryCandidate {
            info,
            domain: SelectionDomain::Listed {
                desired: self.desired.id(),
                owned: self.target.owned.id(),
            },
            coordinate: Coordinate {
                parent: &full_parent,
                name: input.name,
                structural_root: false,
            },
            desired: None,
            shape: Shape {
                source: SelSource::NotRequested,
                target: tgt_kind,
            },
            source_early: None,
            target_early: input.early.target,
            comparison: Comparison::NotAssessed,
        };

        let listed_cand = ListedCandidate {
            observed: DeclaredCandidate::Entry(entry_cand),
            intent: ctx.intent,
            mode: ListedMode::CoupledRemoval,
            relation,
        };
        let mut demands = self.target.guard.demand(listed_cand);
        if demands.source != Demand::NONE {
            return Err(PolicyError::new("source demand for NotRequested census entry"));
        }
        if cfg!(windows) && tgt_kind == Some(Kind::Symlink) {
            demands.target.attributes = true;
        }

        // Verify ownership right in `shape` / lowering — any unowned file or empty directory fails!
        let choice = self
            .selector
            .lower(ctx, entry_cand)
            .map_err(|e| PolicyError::new(e.to_string()))?;

        let mut decision = ShapeDecision {
            assessment: Assessment::Omit,
            demands,
            default_descent: None,
        };
        if let Some(interior) = choice.interior {
            decision = decision.with_descent(Sides::TARGET_ONLY, interior.context);
        }
        Ok(decision)
    }
}

/// Bounded read-only preflight on `Walker` (`DirectoryInput::TargetCensus`) for listed `Collapse`.
#[allow(clippy::too_many_arguments)]
fn listed_collapse_preflight_on_walker<G: ListedGuard>(
    base_rel: &Path,
    target_dir: &Path,
    initial_ctx: &Context,
    source_root: &Path,
    desired: &PreparedLeafList,
    target: &ListedTarget<'_, G>,
    selector: &Selector<'_, G>,
) -> Result<(), Failure> {
    let policy = ListedCensusPolicy {
        base_rel: base_rel.to_path_buf(),
        initial_ctx: initial_ctx.clone(),
        source_root,
        desired,
        target,
        selector,
    };
    let mut walker: Walker<ListedCensusPolicy<'_, G>, (), ()> = Walker::bind_roots_with_config(
        policy,
        target_dir,
        vec![LaneSpec::new(target_dir)],
        WalkerConfig {
            input: DirectoryInput::TargetCensus,
            ..WalkerConfig::default()
        },
    )
    .map_err(|e| Failure::io("preflight collapse", target_dir, std::io::Error::other(e)))?;

    while let Some(step) = walker
        .next_step()
        .map_err(|e| Failure::io("preflight collapse", target_dir, std::io::Error::other(e)))?
    {
        match step {
            Step::Group(visit) => {
                if let Some(obs) = visit.lane(0) {
                    let full_parent = join_rel(base_rel, obs.relative());
                    let ctx = obs.context();
                    run_census_guard_checks(&obs, ctx, &full_parent, source_root, desired, target, selector)?;
                }
                visit.commit_default();
            }
            Step::Finish(_) => {}
            Step::Cleanup(cleanup) => {
                return Err(Failure::io(
                    "preflight collapse",
                    &target_dir.join(&cleanup.relative),
                    std::io::Error::new(std::io::ErrorKind::PermissionDenied, cleanup.primary_error.message),
                ));
            }
        }
    }
    Ok(())
}

/// Bottom-up target removal on `Walker` (`DirectoryInput::TargetCensus`) after preflight succeeds.
#[allow(clippy::too_many_arguments)]
fn listed_collapse_remove_on_walker<G: ListedGuard>(
    base_rel: &Path,
    target_dir: &Path,
    initial_ctx: &Context,
    source_root: &Path,
    desired: &PreparedLeafList,
    target: &ListedTarget<'_, G>,
    state: &mut LaneState<'_, G>,
    parent_scope: &DirectoryScope,
    epoch: &InspectionEpoch,
) -> Result<Progress, Failure> {
    let policy = ListedCensusPolicy {
        base_rel: base_rel.to_path_buf(),
        initial_ctx: initial_ctx.clone(),
        source_root,
        desired,
        target,
        selector: &state.selector,
    };

    struct RemoveFrame {
        scope: DirectoryScope,
        owned_node: NodeId,
        removed: bool,
    }

    let root_frame = RemoveFrame {
        scope: DirectoryScope::new(target_dir, std::iter::empty()),
        owned_node: initial_ctx.owned_node.unwrap(),
        removed: false,
    };
    let mut walker: Walker<ListedCensusPolicy<'_, G>, Option<RemoveFrame>, ()> = Walker::bind_roots_with_config(
        policy,
        target_dir,
        vec![LaneSpec::with_state(target_dir, Some(root_frame), ())],
        WalkerConfig {
            input: DirectoryInput::TargetCensus,
            ..WalkerConfig::default()
        },
    )
    .map_err(|e| Failure::io("remove collapse tree", target_dir, std::io::Error::other(e)))?;

    let mut total: Result<Progress, Failure> = Ok(Progress::default());
    let mut retired_leaves: Vec<LeafId> = Vec::new();
    let mut retired_nodes: Vec<NodeId> = Vec::new();

    while let Some(step) = walker
        .next_step()
        .map_err(|e| Failure::io("remove collapse tree", target_dir, std::io::Error::other(e)))?
    {
        match step {
            Step::Group(mut visit) => {
                let sub_rel = visit.relative().to_path_buf();
                let full_parent = join_rel(base_rel, &sub_rel);
                let mut child_descents = Vec::new();
                let mut leaves_to_remove = Vec::new();
                let mut check_err: Option<Failure> = None;

                if let Some(obs) = visit.lane(0) {
                    let ctx = obs.context();
                    if let Err(f) = run_census_guard_checks(&obs, ctx, &full_parent, source_root, desired, target, &state.selector) {
                        check_err = Some(f);
                    } else {
                        for idx in 0..obs.len() {
                            let entry = obs.entry(idx);
                            let full_rel = join_rel(&full_parent, Path::new(entry.name));
                            let relation = state.selector.relation(ctx, &full_rel);
                            let tgt_kind = entry.target_kind().present().unwrap();
                            let tgt_meta = entry.target.and_then(|t| t.attributes.present()).cloned();
                            if tgt_kind == Kind::Directory {
                                let child_ctx = obs.default_descent(idx).expect("census dir descent").context.clone();
                                let child_abs = target_dir.join(join_rel(&sub_rel, Path::new(entry.name)));
                                child_descents.push(ChildChoice {
                                    name: entry.name.to_os_string(),
                                    sides: Sides::TARGET_ONLY,
                                    context: child_ctx.clone(),
                                    state: Some(RemoveFrame {
                                        scope: DirectoryScope::new(&child_abs, std::iter::empty()),
                                        owned_node: child_ctx.owned_node.unwrap(),
                                        removed: false,
                                    }),
                                    acc: (),
                                });
                            } else {
                                leaves_to_remove.push((
                                    target_dir.join(join_rel(&sub_rel, Path::new(entry.name))),
                                    tgt_kind,
                                    tgt_meta,
                                    relation.owned_leaf.expect("owned leaf in collapse"),
                                ));
                            }
                        }
                    }
                }

                if let Some(f) = check_err {
                    let msg = f.to_string();
                    total = merge([total, Err(f)]);
                    visit.fail_lane(0, LaneError::new("collapse_remove", &full_parent, msg), 0);
                } else {
                    let frame = visit.lane_state_mut(0).expect("state").as_mut().expect("frame");
                    let mut leaf_err: Option<Failure> = None;
                    for (leaf_abs, kind, meta, owned_leaf) in leaves_to_remove {
                        if let Err(f) = frame.scope.ensure_writable(epoch) {
                            leaf_err = Some(f);
                            break;
                        }
                        let res = kernel::remove_leaf_kind(&leaf_abs, kind, meta.as_ref(), epoch);
                        match res {
                            Ok(p) => {
                                total = merge([total, Ok(p)]);
                                retired_leaves.push(owned_leaf);
                            }
                            Err(f) => {
                                leaf_err = Some(f);
                                break;
                            }
                        }
                    }
                    if let Some(f) = leaf_err {
                        let msg = f.to_string();
                        total = merge([total, Err(f)]);
                        visit.fail_lane(0, LaneError::new("collapse_remove_leaf", &full_parent, msg), 0);
                    } else {
                        visit.commit(CommitPlan {
                            lanes: vec![LaneCommit {
                                lane: 0,
                                child_descents,
                                extra_pruned_children: 0,
                            }],
                        });
                    }
                }
            }
            Step::Finish(mut finish) => {
                let Some(mut frame) = finish.state.take() else {
                    continue;
                };
                let path = frame.scope.path().to_path_buf();
                let parent_sc = finish
                    .parent_state
                    .as_deref_mut()
                    .and_then(Option::as_mut)
                    .map(|p| &p.scope)
                    .unwrap_or(parent_scope);
                let rm = (|| {
                    parent_sc.ensure_writable(epoch)?;
                    kernel::remove_directory(&path, epoch)
                })();
                match rm {
                    Ok(p) => {
                        frame.removed = true;
                        total = merge([total, Ok(p)]);
                        retired_nodes.push(frame.owned_node);
                    }
                    Err(f) => {
                        let msg = f.to_string();
                        total = merge([total, Err(f)]);
                        finish.fail_finalization(LaneError::new("collapse_rmdir", &finish.relative, msg), 0);
                    }
                }
                let end = if frame.removed {
                    DirectoryEnd::Removed
                } else {
                    DirectoryEnd::Retained
                };
                let ok = total.is_ok();
                total = frame.scope.finish(total, end, ok, epoch);
            }
            Step::Cleanup(mut cleanup) => {
                if let Some(frame) = cleanup.state.take() {
                    total = frame.scope.finish(total, DirectoryEnd::Retained, false, epoch);
                }
                cleanup.finish(None, None);
            }
        }
    }
    drop(walker);

    for leaf in retired_leaves {
        state.retire_leaf(leaf);
    }
    for node in retired_nodes {
        state.retire_node(node);
    }

    total
}

fn run_census_guard_checks<G: ListedGuard>(
    obs: &diff_dirs_tree_inspect::observation::ObservedLane<'_, Context>,
    ctx: &Context,
    full_parent: &Path,
    source_root: &Path,
    desired: &PreparedLeafList,
    target: &ListedTarget<'_, G>,
    selector: &Selector<'_, G>,
) -> Result<(), Failure> {
    let domain = SelectionDomain::Listed {
        desired: desired.id(),
        owned: target.owned.id(),
    };
    let info = BatchInfo {
        source_root,
        target_root: target.binding.target(),
        relative: full_parent,
        structural_root: false,
        purpose: Purpose::Remove,
    };

    for idx in 0..obs.len() {
        let entry = obs.entry(idx);
        let full_rel = join_rel(full_parent, Path::new(entry.name));
        let relation = selector.relation(ctx, &full_rel);
        let tgt_kind = entry.target_kind().present();
        let entry_cand = DeclaredEntryCandidate {
            info,
            domain,
            coordinate: Coordinate {
                parent: full_parent,
                name: entry.name,
                structural_root: false,
            },
            desired: None,
            shape: Shape {
                source: SelSource::NotRequested,
                target: tgt_kind,
            },
            source_early: None,
            target_early: entry.target.and_then(|t| t.early),
            comparison: Comparison::NotAssessed,
        };
        let listed_cand = ListedCandidate {
            observed: DeclaredCandidate::Entry(entry_cand),
            intent: ctx.intent,
            mode: ListedMode::CoupledRemoval,
            relation,
        };
        let demand = target.guard.demand(listed_cand);
        let tgt_meta = entry.target.and_then(|t| t.attributes.present());
        let tgt_link = entry.target.and_then(|t| t.literal_link.present());
        let facts = EntryFacts {
            source: None,
            target: tgt_kind.and_then(|k| {
                let early = entry_cand
                    .target_early
                    .or_else(|| tgt_meta.map(EarlyFacts::from_acquired_metadata))?;
                Some(SideFacts {
                    early,
                    kind: k,
                    origin: FactOrigin::AcquiredMetadata,
                    attributes: if demand.target.attributes {
                        tgt_meta.map_or(diff_dirs_tree_inspect::Available::NotRequested, diff_dirs_tree_inspect::Available::Known)
                    } else {
                        diff_dirs_tree_inspect::Available::NotRequested
                    },
                    literal_link: if demand.target.literal_link {
                        tgt_link.map_or(diff_dirs_tree_inspect::Available::NotRequested, diff_dirs_tree_inspect::Available::Known)
                    } else {
                        diff_dirs_tree_inspect::Available::NotRequested
                    },
                    comparison: diff_dirs_tree_inspect::Available::NotRequested,
                })
            }),
            paired_comparison: diff_dirs_tree_inspect::Available::NotRequested,
            terminal_comparison: diff_dirs_tree_inspect::Available::NotRequested,
        };
        target.guard.check(listed_cand, facts).map_err(|source| {
            Failure::checked(diff_dirs_tree_inspect::Error::Refused {
                path: target.binding.target().join(&full_rel),
                source,
            })
        })?;
    }
    Ok(())
}

fn build_side_facts<'a>(
    kind: Kind,
    early: Option<EarlyFacts>,
    attributes: Option<&'a Metadata>,
    link: Option<&'a Path>,
) -> SideFacts<'a> {
    let early = early
        .or_else(|| attributes.map(EarlyFacts::from_acquired_metadata))
        .expect("observed listed source entry has early hints or metadata");
    SideFacts {
        early,
        kind,
        origin: FactOrigin::AcquiredMetadata,
        attributes: attributes.map_or(diff_dirs_tree_inspect::Available::NotRequested, diff_dirs_tree_inspect::Available::Known),
        literal_link: link.map_or(diff_dirs_tree_inspect::Available::NotRequested, diff_dirs_tree_inspect::Available::Known),
        comparison: diff_dirs_tree_inspect::Available::NotRequested,
    }
}

fn is_planned_action(action: &Action) -> bool {
    matches!(
        action,
        Action::InstallLeaf
            | Action::RemoveLeaf
            | Action::ReplaceWithLeaf
            | Action::ReplaceWithDirectory { .. }
            | Action::Directory {
                container: Container::Create | Container::Remove,
                ..
            }
    )
}

fn join_rel(base: &Path, sub: &Path) -> PathBuf {
    if base.as_os_str().is_empty() {
        sub.to_path_buf()
    } else if sub.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(sub)
    }
}
