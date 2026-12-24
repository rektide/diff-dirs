//! Manifest / listed reconciliation driven directly by the unified `Walker`
//! (`DirectoryInput::Manifest` with `DeclaredDirectory::{Exact, TargetCensus}`).
//!
//! Uses ONLY neutral observation types (`tree/inspect::observation::*`),
//! active-ancestry `AdmittedRoute` / `RouteValidator`, and route-validated
//! physical primitives (`kernel::prepare_leaf_direct`, `kernel::conform_retained_executable`,
//! `kernel::remove_private_tree`, `platform::*`).

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata, Permissions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_tree_compare::{
    ChildChoice, CommitPlan, LaneCommit, LaneError, LaneOutcome, LaneSpec, Step, Walker,
    WalkerConfig,
};
use diff_dirs_tree_inspect::observation::{
    Assessment, Available, DeclaredDirectory, DeclaredEntry, DirectoryInput, EarlyHints,
    NameAdmission, ObservationPolicy, ObservedLane, PolicyError, RootAdmission, RootBinding,
    ShapeDecision, ShapeInput, SidePresence, Sides, SourceObservation,
};
use diff_dirs_tree_inspect::{
    AdmittedRoute, Comparison, ComparisonRecipe, Demand, DesiredInput, Error as InspectError, Kind,
    LeafExpectation, LeafId, LeafKind, NodeId, RouteValidator, Side, SourceSession,
};

use crate::kernel;
use crate::model::merge;
use crate::platform;
use crate::{Failure, Progress, Report};

use super::selection::{Context, ListedAction, ListedDestination, Mode, Selector};
use super::{
    ListedCandidate, ListedEntryCandidate, ListedError, ListedFacts, ListedGuard, ListedIntent,
    ListedMode, ListedObserved, ListedOutcome, ListedReport, ListedRouteCandidate, ListedSideFacts,
    ListedTarget, ManifestCoverage, PreparedLeafList, RetainedAttributes,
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
        let range = self
            .selector
            .target
            .owned
            .index
            .node(node)
            .unwrap()
            .leaves
            .clone();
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

/// Private staging slot allocated inside a [`ListedScope`].
struct ListedStageSlot {
    path: PathBuf,
    parent: PathBuf,
}

impl ListedStageSlot {
    fn path(&self) -> &Path {
        &self.path
    }
}

enum ListedDirEnd {
    Retained,
    Removed,
    Created { donor: Permissions },
}

/// Minimal route-validated directory scope for listed renewal anchored
/// on active-ancestry [`AdmittedRoute`] + [`RouteValidator`].
struct ListedScope {
    path: PathBuf,
    route: Option<Arc<AdmittedRoute>>,
    prefix: String,
    temporary: Option<tempfile::TempDir>,
    lease: Option<(Permissions, bool)>,
}

impl ListedScope {
    fn new(path: &Path, route: Option<Arc<AdmittedRoute>>) -> Self {
        Self {
            path: path.to_path_buf(),
            route,
            prefix: ".diff-dirs-sync-0-".to_owned(),
            temporary: None,
            lease: None,
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn attach_route(&mut self, route: Option<Arc<AdmittedRoute>>) {
        if self.route.is_none() {
            self.route = route;
        }
    }

    fn reserve_names<'n>(&mut self, names: impl Iterator<Item = &'n OsStr>) {
        let reserved: HashSet<usize> = names
            .filter_map(|name| {
                let bytes = name.as_encoded_bytes();
                let base = b".diff-dirs-sync-";
                if !bytes.get(..base.len())?.eq_ignore_ascii_case(base) {
                    return None;
                }
                let suffix = &bytes[base.len()..];
                let end = suffix.iter().position(|b| *b == b'-')?;
                std::str::from_utf8(&suffix[..end]).ok()?.parse().ok()
            })
            .collect();
        let index = (0..).find(|i| !reserved.contains(i)).unwrap();
        self.prefix = format!(".diff-dirs-sync-{index}-");
    }

    fn validate_parent_route(&self, validator: &RouteValidator) -> Result<(), Failure> {
        if let Some(route) = &self.route
            && route.is_route_valid()
        {
            return Ok(());
        }
        validator
            .validate_directory(&self.path)
            .map(|_| ())
            .map_err(Failure::checked)
    }

    fn read_endpoint_metadata(&self, validator: &RouteValidator) -> Result<Metadata, Failure> {
        if let Some(route) = &self.route
            && route.is_route_valid()
        {
            return route.read_endpoint_attributes().map_err(Failure::checked);
        }
        validator
            .validate_directory(&self.path)
            .map_err(Failure::checked)
    }

    fn note_child_mutation(&self) {
        if let Some(route) = &self.route {
            route.note_child_mutation();
        }
    }

    fn ensure_writable(&mut self, validator: &RouteValidator) -> Result<(), Failure> {
        if self.lease.is_none() {
            let original = self.read_endpoint_metadata(validator)?.permissions();
            let writable = platform::writable(original.clone(), true);
            let changed = !platform::same_permissions(&original, &writable);
            if changed {
                fs::set_permissions(&self.path, writable).map_err(|e| {
                    Failure::io("relax target directory permissions", &self.path, e)
                })?;
                if let Some(route) = &self.route {
                    route.invalidate_attributes();
                }
            }
            self.lease = Some((original, changed));
        }
        Ok(())
    }

    fn stage_slot(
        &mut self,
        index: usize,
        to: &Path,
        validator: &RouteValidator,
    ) -> Result<ListedStageSlot, Failure> {
        self.ensure_writable(validator)?;
        if self.temporary.is_none() {
            let mut builder = tempfile::Builder::new();
            builder.prefix(&self.prefix);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                builder.permissions(Permissions::from_mode(0o700));
            }
            let dir = builder
                .tempdir_in(&self.path)
                .map_err(|e| Failure::io("create private staging directory", to, e))?;
            self.note_child_mutation();
            let temp_path = dir.path().to_path_buf();
            self.temporary = Some(dir);
            let actual = validator
                .validate_directory(&temp_path)
                .map_err(Failure::checked)?
                .permissions();
            fs::set_permissions(&temp_path, platform::writable(actual, true))
                .map_err(|e| Failure::io("relax private staging directory", &temp_path, e))?;
        }
        Ok(ListedStageSlot {
            path: self
                .temporary
                .as_ref()
                .unwrap()
                .path()
                .join(index.to_string()),
            parent: self.path.clone(),
        })
    }

    fn publish(
        &self,
        slot: &ListedStageSlot,
        destination: &Path,
        grant: ListedDestination,
        expected: Option<Kind>,
        cleared: bool,
        validator: &RouteValidator,
    ) -> Result<(), Failure> {
        if destination.parent() != Some(self.path.as_path()) {
            return Err(Failure::invalid(
                "bind destination",
                destination,
                "destination is outside its containing scope",
            ));
        }
        if slot.parent != self.path {
            return Err(Failure::invalid(
                "publish prepared node",
                destination,
                "private slot belongs to another containing scope",
            ));
        }
        self.validate_parent_route(validator)?;

        // Absent-only / post-clear publication: use verified kernel non-overwriting atomic
        // rename (`renameat2(RENAME_NOREPLACE)` on Linux, `renameatx_np(RENAME_EXCL)` on macOS)
        // to eliminate TOCTOU races and preserve any unexpected collider untouched.
        if cleared || grant == ListedDestination::AbsentOnly || expected.is_none() {
            match platform::atomic_noreplace_rename(slot.path(), destination) {
                Ok(()) => {
                    self.note_child_mutation();
                    return Ok(());
                }
                Err(platform::AtomicRenameError::AlreadyExists(_)) => {
                    return Err(Failure::invalid(
                        "publish prepared node",
                        destination,
                        "destination changed or exceeds selected grant",
                    ));
                }
                Err(platform::AtomicRenameError::Unsupported(_)) => {
                    // Explicitly documented named-stable-tree fallback ONLY when the OS or
                    // filesystem lacks a verified kernel no-replace rename primitive
                    // (see `transfer/sync/README.md`).
                    let actual = match fs::symlink_metadata(destination) {
                        Ok(m) => Some(Kind::from_metadata(&m)),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                        Err(e) => {
                            return Err(Failure::io(
                                "inspect publication destination",
                                destination,
                                e,
                            ));
                        }
                    };
                    if actual.is_some() {
                        return Err(Failure::invalid(
                            "publish prepared node",
                            destination,
                            "destination changed or exceeds selected grant",
                        ));
                    }
                    fs::rename(slot.path(), destination)
                        .map_err(|e| Failure::io("install prepared node", destination, e))?;
                    self.note_child_mutation();
                    return Ok(());
                }
                Err(platform::AtomicRenameError::Io(e)) => {
                    return Err(Failure::io("install prepared node", destination, e));
                }
            }
        }

        // Occupied owned leaf (`ReplaceLeaf`): validate expected leaf kind on the admitted route,
        // then perform an atomic overwriting rename.
        let actual = match fs::symlink_metadata(destination) {
            Ok(m) => Some(Kind::from_metadata(&m)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(Failure::io(
                    "inspect publication destination",
                    destination,
                    e,
                ));
            }
        };
        if !(actual == expected && actual.is_some_and(Kind::is_leaf)) {
            return Err(Failure::invalid(
                "publish prepared node",
                destination,
                "destination changed or exceeds selected grant",
            ));
        }
        fs::rename(slot.path(), destination)
            .map_err(|e| Failure::io("install prepared node", destination, e))?;
        self.note_child_mutation();
        Ok(())
    }

    fn clean(
        &mut self,
        mut result: Result<Progress, Failure>,
        complete: bool,
    ) -> Result<Progress, Failure> {
        if let Some(temporary) = self.temporary.take() {
            let path = temporary.keep();
            let cleaned = if complete {
                fs::remove_dir(&path)
                    .map_err(|e| Failure::io("clean private staging directory", &path, e))
            } else {
                kernel::remove_private_tree(&path, kernel::Phases::NONE)
            };
            self.note_child_mutation();
            if let Err(mut failure) = cleaned {
                failure.primary.operation = "clean private staging directory";
                failure.completed = Progress::default();
                result = merge([result, Err(failure)]);
            }
        }
        result
    }

    fn finish(
        mut self,
        result: Result<Progress, Failure>,
        end: ListedDirEnd,
        complete: bool,
    ) -> Result<Progress, Failure> {
        let mut result = self.clean(result, complete);
        let lease = self.lease.take();
        let relaxed = lease.as_ref().is_some_and(|(_, changed)| *changed);
        if relaxed {
            kernel::add_progress(
                &mut result,
                Progress {
                    directory_permissions_set: 1,
                    ..Progress::default()
                },
            );
        }
        let permissions = match end {
            ListedDirEnd::Created { donor } => Some(donor),
            ListedDirEnd::Retained if relaxed => lease.map(|(p, _)| p),
            _ => None,
        };
        if let Some(permissions) = permissions {
            match fs::set_permissions(&self.path, permissions) {
                Ok(()) => {
                    if let Some(route) = &self.route {
                        route.invalidate_attributes();
                    }
                    kernel::add_progress(
                        &mut result,
                        Progress {
                            directory_permissions_set: 1,
                            ..Progress::default()
                        },
                    );
                }
                Err(e) => {
                    result = merge([
                        result,
                        Err(Failure::io("finalize directory permissions", &self.path, e)),
                    ])
                }
            }
        }
        result
    }
}

fn remove_leaf_at(
    path: &Path,
    kind: Kind,
    attributes: Option<&Metadata>,
    parent: &ListedScope,
) -> Result<Progress, Failure> {
    platform::remove_leaf(path, kind, attributes)
        .map_err(|e| Failure::io("remove leaf", path, e))?;
    parent.note_child_mutation();
    Ok(if kind == Kind::Symlink {
        Progress {
            symlinks_removed: 1,
            ..Progress::default()
        }
    } else {
        Progress {
            files_removed: 1,
            ..Progress::default()
        }
    })
}

fn create_directory_at(path: &Path, parent: &ListedScope) -> Result<(), Failure> {
    fs::create_dir(path).map_err(|e| Failure::io("create directory", path, e))?;
    parent.note_child_mutation();
    Ok(())
}

fn remove_directory_at(path: &Path, parent: &ListedScope) -> Result<Progress, Failure> {
    fs::remove_dir(path).map_err(|e| Failure::io("remove directory", path, e))?;
    parent.note_child_mutation();
    Ok(Progress {
        directories_removed: 1,
        ..Progress::default()
    })
}

/// Per-frame physical scope stored directly in `Walker`'s `S` frame state.
enum ListedFrameKind {
    Root {
        root_parent: Option<ListedScope>,
        root_donor: Option<Permissions>,
    },
    Keep,
    Created {
        donor: Permissions,
    },
    Expand {
        slot: ListedStageSlot,
        old_kind: Kind,
        old_attributes: Option<Box<Metadata>>,
        old_leaf: LeafId,
        donor: Permissions,
    },
}

struct ListedFrame {
    scope: ListedScope,
    output: PathBuf,
    inside_private: bool,
    local_progress: Result<Progress, Failure>,
    local_installed: u64,
    kind: ListedFrameKind,
}

impl ListedFrame {
    fn add_local_progress(
        &mut self,
        lane: &mut LaneState<'_, impl ListedGuard>,
        res: Result<Progress, Failure>,
    ) {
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

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> Result<RootAdmission<Self::Context>, PolicyError> {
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

    fn names(
        &self,
        ctx: &Self::Context,
        parent: &Path,
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        let selector = &self.selectors[ctx.lane];
        let rel = join_rel(parent, Path::new(name));
        let rel_info = selector.relation(&ctx.inner, &rel);
        if rel_info.desired.is_some()
            || rel_info.owned_leaf.is_some()
            || rel_info.owned_directory.is_some()
        {
            NameAdmission::Observe
        } else {
            NameAdmission::Prune
        }
    }

    fn shape(
        &self,
        ctx: &Self::Context,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        let selector = &self.selectors[ctx.lane];
        let target = &self.targets[ctx.lane];
        let rel = join_rel(input.parent_rel, Path::new(input.name));
        let relation = selector.relation(&ctx.inner, &rel);

        let src_kind = input
            .source_kind
            .observed()
            .and_then(|avail| avail.present());
        let tgt_kind = input.target_kind.present();

        let candidate = ListedEntryCandidate {
            source_root: self.source_root,
            target_root: target.binding.target(),
            parent: input.parent_rel,
            name: input.name,
            desired: relation.desired,
            source_kind: input.source_kind,
            target_kind: input.target_kind,
            source_early: input.early.source,
            target_early: input.early.target,
            comparison: Comparison::NotAssessed,
        };

        let guard_demand = target.guard.demand(ListedCandidate {
            observed: ListedObserved::Entry(candidate),
            intent: ctx.inner.intent,
            mode: Self::mode_of(&ctx.inner.mode),
            relation,
        });

        if relation.desired.is_none() && guard_demand.source != Demand::NONE {
            return Err(PolicyError::new(
                "source demand for NotRequested declared input",
            ));
        }

        let mut demands = guard_demand;

        // Add execution demands only for requested sides.
        match relation.desired {
            Some(DesiredInput::Leaf { .. }) => match src_kind {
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
                if src_kind == Some(Kind::Directory) {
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
            && matches!(
                (src_kind, tgt_kind),
                (Some(Kind::File), Some(Kind::File)) | (Some(Kind::Symlink), Some(Kind::Symlink))
            )
        {
            if ctx.inner.retained_attributes == RetainedAttributes::ManifestExecutable
                && tgt_kind == Some(Kind::File)
            {
                demands.target.attributes = true;
            }
            return Ok(ShapeDecision::compare(
                ComparisonRecipe::stat(checks),
                demands,
            ));
        }

        Ok(ShapeDecision {
            assessment: Assessment::Omit,
            demands,
            default_descent: None,
        })
    }
}

/// Build the union `DirectoryInput::Manifest` map across `desired` and all lanes' `owned` sets.
fn build_manifest<G: ListedGuard>(
    desired: &PreparedLeafList,
    targets: &[ListedTarget<'_, G>],
) -> DirectoryInput {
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

    DirectoryInput::manifest(manifest)
}

/// Entry point for unified `Walker`-backed manifest reconciliation.
pub(super) fn run<G: ListedGuard>(
    source: &SourceSession,
    desired: &PreparedLeafList,
    targets: &[ListedTarget<'_, G>],
) -> Result<ListedReport, ListedError> {
    // Structural request errors refuse atomically before any route/guard/I/O.
    for (i, target) in targets.iter().enumerate() {
        if target.binding.source() != source.root() {
            return Err(ListedError::InvalidState(
                "listed source binding differs from source generation",
            ));
        }
        if target.id.0.is_empty() || targets[..i].iter().any(|t| t.id == target.id) {
            return Err(ListedError::InvalidState(
                "listed target IDs must be nonempty and distinct",
            ));
        }
        for prior in &targets[..i] {
            if prior.binding.target().starts_with(target.binding.target())
                || target.binding.target().starts_with(prior.binding.target())
            {
                return Err(ListedError::InvalidState("listed target roots overlap"));
            }
        }
    }

    let selectors: Vec<Selector<'_, G>> =
        targets.iter().map(|t| Selector::new(desired, t)).collect();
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
                scope: ListedScope::new(&output, None),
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

    let validator = RouteValidator::new();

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
    .map_err(|e| {
        ListedError::Binding(Box::new(Failure::io(
            "bind listed walker",
            source.root(),
            io::Error::other(e),
        )))
    })?;

    while let Some(step) = walker.next_step().map_err(|e| {
        ListedError::Binding(Box::new(Failure::io(
            "step listed walker",
            source.root(),
            io::Error::other(e),
        )))
    })? {
        match step {
            Step::Group(mut visit) => {
                let rel = visit.relative().to_path_buf();
                let participating = visit.participating_lanes();
                let source_route = visit.source_route().cloned();
                let mut plan = CommitPlan::default();

                for lane_id in participating {
                    let state = &mut lane_states[lane_id];
                    let target = &targets[lane_id];
                    let target_route = visit.target_route(lane_id).cloned();

                    // Phase 1: Validate route guards + ALL entries in this directory BEFORE any effect!
                    let (sides, validation) = {
                        let obs = visit.lane(lane_id).expect("participating lane");
                        let ctx = obs.context().inner.clone();
                        let sides = obs.sides();
                        let val = validate_and_lower_group(
                            &obs,
                            &ctx,
                            sides,
                            &rel,
                            source.root(),
                            source_route.as_deref(),
                            target_route.as_deref(),
                            target,
                            &state.selector,
                            &validator,
                        );
                        (sides, val)
                    };
                    let validated = match validation {
                        Ok(entries) => entries,
                        Err(failure) => {
                            let msg = failure.to_string();
                            state.record_failure(failure);
                            visit.fail_lane(
                                lane_id,
                                LaneError::new("validate_listed", &rel, msg),
                                0,
                            );
                            continue;
                        }
                    };
                    let frame = visit
                        .lane_state_mut(lane_id)
                        .expect("lane state")
                        .as_mut()
                        .expect("frame");
                    frame.scope.attach_route(target_route);

                    // Reserve observed entry names on the frame's `ListedScope`.
                    frame
                        .scope
                        .reserve_names(validated.iter().map(|e| e.name.as_os_str()));

                    // Credit planned/policy counts & retire absent owned entries.
                    for v in &validated {
                        state.planned += u64::from(v.action.is_planned());
                        if matches!(v.action, ListedAction::PreserveTree) && v.target_kind.is_some()
                        {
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
                        match create_absent_root(
                            frame,
                            source.root(),
                            source_route.as_deref(),
                            &validator,
                        ) {
                            Ok(progress) => {
                                state.record_result(Ok(progress));
                            }
                            Err(failure) => {
                                effect_err = Some(failure);
                            }
                        }
                    }

                    // Phase 2: Execute immediate leaf effects and open child frames.
                    let mut child_descents: Vec<
                        ChildChoice<ListedWalkerContext, Option<ListedFrame>, ()>,
                    > = Vec::new();
                    if effect_err.is_none() {
                        for (slot_idx, v) in validated.into_iter().enumerate() {
                            let entry_rel = join_rel(&rel, Path::new(&v.name));
                            let output = frame.output.join(&v.name);
                            let from = source.root().join(&entry_rel);

                            let res: Result<(), Failure> = match v.action {
                                ListedAction::KeepLeaf => {
                                    if target.retained_attributes
                                        == RetainedAttributes::ManifestExecutable
                                        && let Some(DesiredInput::Leaf {
                                            expected:
                                                LeafExpectation::Exact {
                                                    executable: Some(executable),
                                                    ..
                                                },
                                            ..
                                        }) = v.relation.desired
                                    {
                                        let target_meta = v
                                            .target_meta
                                            .as_deref()
                                            .expect("compatible regular comparison requires target attributes");
                                        match kernel::conform_retained_executable(
                                            &output,
                                            target_meta,
                                            v.source_meta.as_deref(),
                                            Some(&from),
                                            executable,
                                            kernel::Phases::NONE,
                                        ) {
                                            Ok(changed) => {
                                                state.retained_permissions_set +=
                                                    u64::from(changed);
                                            }
                                            Err(err) => {
                                                let failure = match err {
                                                    kernel::ConformExecutableError::Refused(
                                                        reason,
                                                    ) => Failure::refused(
                                                        "conform retained executable",
                                                        &output,
                                                        reason,
                                                    ),
                                                    kernel::ConformExecutableError::Io(e) => {
                                                        Failure::io(
                                                            "conform retained executable",
                                                            &output,
                                                            e,
                                                        )
                                                    }
                                                    kernel::ConformExecutableError::Unsupported(
                                                        reason,
                                                    ) => Failure::invalid(
                                                        "conform retained executable",
                                                        &output,
                                                        reason,
                                                    ),
                                                };
                                                effect_err = Some(failure);
                                                break;
                                            }
                                        }
                                    }
                                    state.retained += 1;
                                    Ok(())
                                }
                                ListedAction::ConfirmAbsent | ListedAction::PreserveTree => Ok(()),
                                ListedAction::InstallLeaf { destination } => (|| {
                                    let staged =
                                        frame.scope.stage_slot(slot_idx, &output, &validator)?;
                                    let leaf = kernel::prepare_leaf_direct(
                                        &from,
                                        v.source_kind.unwrap(),
                                        v.source_meta.as_deref(),
                                        v.source_link.as_deref(),
                                        staged.path(),
                                        &output,
                                        target.binding.copy_policy(),
                                        target.binding.postcheck(),
                                        kernel::Phases::NONE,
                                    )?;
                                    frame.scope.publish(
                                        &staged,
                                        &output,
                                        destination,
                                        v.target_kind,
                                        false,
                                        &validator,
                                    )?;
                                    frame.add_local_progress(state, Ok(leaf.progress));
                                    frame.add_local_installed(state, 1);
                                    Ok(())
                                })(
                                ),
                                ListedAction::RemoveLeaf { owned_leaf } => (|| {
                                    frame.scope.ensure_writable(&validator)?;
                                    let progress = remove_leaf_at(
                                        &output,
                                        v.target_kind.unwrap(),
                                        v.target_meta.as_deref(),
                                        &frame.scope,
                                    )?;
                                    frame.add_local_progress(state, Ok(progress));
                                    state.retire_leaf(owned_leaf);
                                    Ok(())
                                })(
                                ),
                                ListedAction::KeepDir { child: child_ctx } => {
                                    let child_sides = Sides {
                                        source: v.relation.desired.is_some(),
                                        target: true,
                                    };
                                    let child_frame = ListedFrame {
                                        scope: ListedScope::new(&output, None),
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
                                ListedAction::CreateDir { child: child_ctx } => (|| {
                                    let donor = v.source_meta.as_deref().unwrap().permissions();
                                    frame.scope.ensure_writable(&validator)?;
                                    create_directory_at(&output, &frame.scope)?;
                                    let mut child_scope = ListedScope::new(&output, None);
                                    frame.add_local_progress(
                                        state,
                                        Ok(Progress {
                                            directories_created: 1,
                                            ..Progress::default()
                                        }),
                                    );
                                    if let Err(failure) = child_scope.ensure_writable(&validator) {
                                        let finished = child_scope.finish(
                                            Err(failure),
                                            ListedDirEnd::Created { donor },
                                            false,
                                        );
                                        state.record_result(finished);
                                        return Ok(());
                                    }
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
                                })(
                                ),
                                ListedAction::ExpandDir {
                                    owned_leaf,
                                    child: child_ctx,
                                } => (|| {
                                    let donor = v.source_meta.as_deref().unwrap().permissions();
                                    let staged =
                                        frame.scope.stage_slot(slot_idx, &output, &validator)?;
                                    create_directory_at(staged.path(), &frame.scope)?;
                                    let mut child_scope = ListedScope::new(staged.path(), None);
                                    if let Err(failure) = child_scope.ensure_writable(&validator) {
                                        let finished = kernel::discard_private(child_scope.finish(
                                            Err(failure),
                                            ListedDirEnd::Created { donor },
                                            false,
                                        ));
                                        state.record_result(finished);
                                        return Ok(());
                                    }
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
                                            old_attributes: v
                                                .target_meta
                                                .as_deref()
                                                .cloned()
                                                .map(Box::new),
                                            old_leaf: owned_leaf,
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
                                ListedAction::CollapseToLeaf { child: coupled_ctx } => (|| {
                                    // 1. Bounded read-only preflight on `Walker` (`DirectoryInput::TargetCensus`).
                                    listed_collapse_preflight_on_walker(
                                        &entry_rel,
                                        &output,
                                        &coupled_ctx,
                                        source.root(),
                                        target,
                                        &state.selector,
                                    )?;
                                    // 2. Stage replacement leaf in parent arena slot.
                                    let staged =
                                        frame.scope.stage_slot(slot_idx, &output, &validator)?;
                                    let leaf = kernel::prepare_leaf_direct(
                                        &from,
                                        v.source_kind.unwrap(),
                                        v.source_meta.as_deref(),
                                        v.source_link.as_deref(),
                                        staged.path(),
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
                                        target,
                                        state,
                                        &mut frame.scope,
                                        &validator,
                                    );
                                    frame.add_local_progress(state, removed);
                                    if state.failed {
                                        return Ok(());
                                    }
                                    // 4. Publish staged replacement leaf into cleared destination.
                                    frame.scope.publish(
                                        &staged,
                                        &output,
                                        ListedDestination::ReplaceTree,
                                        v.target_kind,
                                        true,
                                        &validator,
                                    )?;
                                    frame.add_local_progress(state, Ok(leaf.progress));
                                    state.installed += 1;
                                    Ok(())
                                })(
                                ),
                                ListedAction::RemoveDir { .. } => Err(Failure::invalid(
                                    "dispatch listed batch",
                                    &entry_rel,
                                    "unreachable remove-dir action outside coupled census",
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
                                cleanup_listed_frame(cf, state);
                            }
                        }
                        visit.fail_lane(lane_id, LaneError::new("apply_listed", &rel, msg), 0);
                    } else if state.failed {
                        for mut child in child_descents.into_iter().rev() {
                            if let Some(cf) = child.state.take() {
                                cleanup_listed_frame(cf, state);
                            }
                        }
                        visit.fail_lane(
                            lane_id,
                            LaneError::new("apply_listed", &rel, "listed effect failed"),
                            0,
                        );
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
                    ListedFrameKind::Root {
                        root_parent,
                        root_donor,
                    } => {
                        let end = root_donor.map_or(ListedDirEnd::Retained, |donor| {
                            ListedDirEnd::Created { donor }
                        });
                        let mut res =
                            frame
                                .scope
                                .finish(Ok(Progress::default()), end, !state.failed);
                        if let Some(parent) = root_parent {
                            let ok = res.is_ok();
                            res = parent.finish(res, ListedDirEnd::Retained, ok);
                        }
                        if let Err(f) = res {
                            let msg = f.to_string();
                            state.record_failure(f);
                            finish.fail_finalization(
                                LaneError::new("finish_listed_root", &rel, msg),
                                0,
                            );
                        } else if let Ok(p) = res {
                            state.record_result(Ok(p));
                        }
                    }
                    ListedFrameKind::Keep => {
                        let res = frame.scope.finish(
                            frame.local_progress,
                            ListedDirEnd::Retained,
                            !state.failed,
                        );
                        if let Err(f) = res {
                            let res = if frame.inside_private {
                                kernel::discard_private(Err(f))
                            } else {
                                Err(f)
                            };
                            let msg = res.as_ref().unwrap_err().to_string();
                            state.record_result(res);
                            finish.fail_finalization(
                                LaneError::new("finish_listed_dir", &rel, msg),
                                0,
                            );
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
                        let res = frame.scope.finish(
                            frame.local_progress,
                            ListedDirEnd::Created { donor },
                            !state.failed,
                        );
                        if let Err(f) = res {
                            let res = if frame.inside_private {
                                kernel::discard_private(Err(f))
                            } else {
                                Err(f)
                            };
                            let msg = res.as_ref().unwrap_err().to_string();
                            state.record_result(res);
                            finish.fail_finalization(
                                LaneError::new("finish_listed_created", &rel, msg),
                                0,
                            );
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
                        let fin = frame.scope.finish(
                            frame.local_progress,
                            ListedDirEnd::Created { donor },
                            !state.failed,
                        );
                        match fin {
                            Ok(mut staged_done) => {
                                let parent = finish
                                    .parent_state
                                    .as_deref_mut()
                                    .and_then(Option::as_mut)
                                    .expect("expand has parent frame");
                                let to = targets[lane_id].binding.target().join(&rel);
                                let pub_res: Result<(), Failure> = (|| {
                                    parent.scope.ensure_writable(&validator)?;
                                    let removed = remove_leaf_at(
                                        &to,
                                        old_kind,
                                        old_attributes.as_deref(),
                                        &parent.scope,
                                    )?;
                                    state.record_result(Ok(removed));
                                    state.retire_leaf(old_leaf);
                                    parent.scope.publish(
                                        &slot,
                                        &to,
                                        ListedDestination::ReplaceLeaf,
                                        Some(old_kind),
                                        true,
                                        &validator,
                                    )?;
                                    Ok(())
                                })(
                                );
                                match pub_res {
                                    Ok(()) => {
                                        staged_done.directories_created += 1;
                                        state.installed += staged_installed;
                                        state.record_result(Ok(staged_done));
                                    }
                                    Err(f) => {
                                        let msg = f.to_string();
                                        state.record_failure(f);
                                        finish.fail_finalization(
                                            LaneError::new("publish_listed_expand", &rel, msg),
                                            0,
                                        );
                                    }
                                }
                            }
                            Err(f) => {
                                let discarded = kernel::discard_private(Err(f));
                                let msg = discarded.as_ref().unwrap_err().to_string();
                                state.record_result(discarded);
                                finish.fail_finalization(
                                    LaneError::new("finish_listed_expand", &rel, msg),
                                    0,
                                );
                            }
                        }
                    }
                }
            }

            Step::Cleanup(mut cleanup) => {
                let lane_id = cleanup.lane;
                let state = &mut lane_states[lane_id];
                if !state.failed {
                    let failure = lane_error_to_failure(
                        targets[lane_id].binding.target(),
                        &cleanup.primary_error,
                    );
                    state.record_failure(failure);
                }
                if let Some(frame) = cleanup.state.take() {
                    cleanup_listed_frame(frame, state);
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
        .enumerate()
        .map(|(lane_idx, lane)| {
            let mut result = lane.result;
            let walker_outcome = walker.lane_outcome(lane_idx);
            if !lane.failed
                && let Some(LaneOutcome::Failed { primary, .. }) = walker_outcome
            {
                let failure = lane_error_to_failure(lane.selector.target.binding.target(), primary);
                result = merge([result, Err(failure)]);
            }
            let owned_obsolete = if lane.selector.target.intent == ListedIntent::CreateAbsent {
                0
            } else {
                lane.selector
                    .target
                    .owned
                    .paths()
                    .filter(|p| desired.index.exact_leaf(p).is_none())
                    .count() as u64
            };
            let mut coverage = ManifestCoverage {
                desired: desired.len() as u64,
                installed: lane.installed,
                retained: lane.retained,
                owned_obsolete,
                owned_retired: lane.retired.len() as u64,
                complete: false,
            };
            let walker_completed = matches!(walker_outcome, Some(LaneOutcome::Completed));
            if result.is_ok()
                && (!walker_completed
                    || coverage.installed + coverage.retained != coverage.desired
                    || coverage.owned_retired != coverage.owned_obsolete)
            {
                let missing = Failure::invalid(
                    "finish listed coverage",
                    lane.selector.target.binding.target(),
                    "manifest obligations did not all complete",
                );
                result = merge([result, Err(missing)]);
            }
            coverage.complete = walker_completed
                && result.is_ok()
                && coverage.installed + coverage.retained == coverage.desired
                && coverage.owned_retired == coverage.owned_obsolete;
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

fn lane_error_to_failure(target_root: &Path, err: &LaneError) -> Failure {
    if let Some(src) = &err.source {
        return Failure::checked(clone_inspect_error(src));
    }
    let path = if err.relative.as_os_str().is_empty() {
        target_root.to_path_buf()
    } else {
        target_root.join(&err.relative)
    };
    Failure::io(err.stage, &path, io::Error::other(err.message.clone()))
}

fn clone_inspect_error(err: &InspectError) -> InspectError {
    match err {
        InspectError::Io {
            path,
            operation,
            source,
        } => InspectError::Io {
            path: path.clone(),
            operation,
            source: source
                .raw_os_error()
                .map(io::Error::from_raw_os_error)
                .unwrap_or_else(|| io::Error::new(source.kind(), source.to_string())),
        },
        InspectError::NotDirectory { path } => InspectError::NotDirectory { path: path.clone() },
        InspectError::UnsupportedEntry { path } => {
            InspectError::UnsupportedEntry { path: path.clone() }
        }
        InspectError::Refused { path, source } => InspectError::Refused {
            path: path.clone(),
            source: source.to_string().into(),
        },
    }
}

fn cleanup_listed_frame<G: ListedGuard>(frame: ListedFrame, state: &mut LaneState<'_, G>) {
    match frame.kind {
        ListedFrameKind::Root {
            root_parent,
            root_donor,
        } => {
            let end = root_donor.map_or(ListedDirEnd::Retained, |donor| ListedDirEnd::Created {
                donor,
            });
            let mut res = frame.scope.finish(Ok(Progress::default()), end, false);
            if let Some(parent) = root_parent {
                let ok = res.is_ok();
                res = parent.finish(res, ListedDirEnd::Retained, ok);
            }
            state.record_result(res);
        }
        ListedFrameKind::Keep => {
            let res = frame
                .scope
                .finish(Ok(Progress::default()), ListedDirEnd::Retained, false);
            if frame.inside_private {
                let _ = kernel::discard_private(res);
            } else {
                state.record_result(res);
            }
        }
        ListedFrameKind::Created { donor } => {
            let res = frame.scope.finish(
                Ok(Progress::default()),
                ListedDirEnd::Created { donor },
                false,
            );
            if frame.inside_private {
                let _ = kernel::discard_private(res);
            } else {
                state.record_result(res);
            }
        }
        ListedFrameKind::Expand { donor, .. } => {
            let res = kernel::discard_private(frame.scope.finish(
                Ok(Progress::default()),
                ListedDirEnd::Created { donor },
                false,
            ));
            if let Err(f) = res {
                state.record_failure(f);
            }
        }
    }
}

fn create_absent_root(
    frame: &mut ListedFrame,
    source_root: &Path,
    source_route: Option<&AdmittedRoute>,
    validator: &RouteValidator,
) -> Result<Progress, Failure> {
    let donor = match source_route {
        Some(route) if route.is_route_valid() => route
            .read_endpoint_attributes()
            .map_err(Failure::checked)?
            .permissions(),
        _ => validator
            .validate_directory(source_root)
            .map_err(Failure::checked)?
            .permissions(),
    };
    let parent_dir = frame.output.parent().ok_or_else(|| {
        Failure::invalid(
            "create listed root",
            &frame.output,
            "target root has no parent",
        )
    })?;
    let mut parent_scope = ListedScope::new(parent_dir, None);
    parent_scope.ensure_writable(validator)?;
    create_directory_at(frame.scope.path(), &parent_scope)?;
    if let ListedFrameKind::Root {
        root_parent,
        root_donor,
    } = &mut frame.kind
    {
        *root_parent = Some(parent_scope);
        *root_donor = Some(donor);
    }
    frame.scope.ensure_writable(validator)?;
    Ok(Progress {
        directories_created: 1,
        ..Progress::default()
    })
}

struct ValidatedEntry {
    name: OsString,
    relation: super::ListedRelation,
    action: ListedAction,
    source_kind: Option<Kind>,
    target_kind: Option<Kind>,
    source_meta: Option<Arc<Metadata>>,
    target_meta: Option<Arc<Metadata>>,
    source_link: Option<PathBuf>,
}

#[allow(clippy::too_many_arguments)]
fn validate_and_lower_group<G: ListedGuard>(
    obs: &ObservedLane<'_, ListedWalkerContext>,
    ctx: &Context,
    sides: Sides,
    rel: &Path,
    source_root: &Path,
    source_route: Option<&AdmittedRoute>,
    target_route: Option<&AdmittedRoute>,
    target: &ListedTarget<'_, G>,
    selector: &Selector<'_, G>,
    validator: &RouteValidator,
) -> Result<Vec<ValidatedEntry>, Failure> {
    selector.validate_context(rel, ctx).map_err(|source| {
        Failure::checked(diff_dirs_tree_inspect::Error::Refused {
            path: target.binding.target().join(rel),
            source,
        })
    })?;

    let listed_mode = match ctx.mode {
        Mode::Declared => ListedMode::Declared,
        Mode::Prepare => ListedMode::DesiredPreparation,
        Mode::Coupled { .. } => ListedMode::CoupledRemoval,
    };

    // Route-level guard checks (for CheckedListedGuard / seed_leaves).
    let route_relation = selector.relation(ctx, rel);
    for (present, side, abs, admitted) in [
        (
            sides.source,
            Side::Original,
            join_rel(source_root, rel),
            source_route,
        ),
        (
            sides.target,
            Side::Target,
            join_rel(target.binding.target(), rel),
            target_route,
        ),
    ] {
        if !present {
            continue;
        }
        let route_cand = ListedObserved::Route(ListedRouteCandidate {
            source_root,
            target_root: target.binding.target(),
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
            Some(match admitted {
                Some(route) if route.is_route_valid() => {
                    route.read_endpoint_attributes().map_err(Failure::checked)?
                }
                _ => validator
                    .validate_directory(&abs)
                    .map_err(Failure::checked)?,
            })
        } else {
            None
        };
        let side_facts = meta.as_ref().map(|m| ListedSideFacts {
            early: Some(diff_dirs_tree_inspect::EarlyFacts::from_root_metadata(m)),
            kind: Kind::Directory,
            attributes: Available::Present(m),
            literal_link: Available::NotRequested,
        });
        let facts = ListedFacts {
            source: (side == Side::Original).then_some(side_facts).flatten(),
            target: (side == Side::Target).then_some(side_facts).flatten(),
        };
        target.guard.check(listed_cand, facts).map_err(|source| {
            Failure::checked(diff_dirs_tree_inspect::Error::Refused { path: abs, source })
        })?;
    }

    let mut out = Vec::with_capacity(obs.len());
    for idx in 0..obs.len() {
        let entry = obs.entry(idx);
        let entry_rel = join_rel(rel, Path::new(entry.name));
        let relation = selector.relation(ctx, &entry_rel);

        let src_kind_obs = match entry.source {
            SourceObservation::NotRequested => SourceObservation::NotRequested,
            SourceObservation::Observed(None) => SourceObservation::Observed(Available::Absent),
            SourceObservation::Observed(Some(s)) => SourceObservation::Observed(s.kind),
        };
        let src_kind = src_kind_obs.observed().and_then(|avail| avail.present());
        let tgt_kind_obs = entry.target_kind();
        let tgt_kind = tgt_kind_obs.present();

        let source_meta = match entry.source {
            SourceObservation::Observed(Some(s)) => {
                s.attributes.present().map(|m| Arc::new(m.clone()))
            }
            _ => None,
        };
        let target_meta = entry
            .target
            .and_then(|t| t.attributes.present())
            .map(|m| Arc::new(m.clone()));
        let source_link = match entry.source {
            SourceObservation::Observed(Some(s)) => s.literal_link.present().map(Path::to_path_buf),
            _ => None,
        };
        let target_link = entry
            .target
            .and_then(|t| t.literal_link.present())
            .map(Path::to_path_buf);

        // Enforce exact desired-leaf / desired-directory expectations BEFORE any effect!
        let src_abs = source_root.join(&entry_rel);
        match relation.desired {
            Some(DesiredInput::Leaf { expected, .. }) => {
                let Some(sk) = src_kind else {
                    return Err(Failure::invalid(
                        "validate desired leaf",
                        &src_abs,
                        "desired source leaf is absent",
                    ));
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
                                .ok_or_else(|| {
                                    Failure::invalid(
                                        "validate desired leaf",
                                        &src_abs,
                                        "missing source attributes",
                                    )
                                })?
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
                if src_kind != Some(Kind::Directory) {
                    return Err(Failure::invalid(
                        "validate desired directory",
                        &src_abs,
                        "desired source routing directory is missing or not a directory",
                    ));
                }
            }
            None => {}
        }

        let source_early = match entry.source {
            SourceObservation::Observed(Some(s)) => s.early,
            _ => None,
        };
        let target_early = entry.target.and_then(|t| t.early);

        let entry_cand = ListedEntryCandidate {
            source_root,
            target_root: target.binding.target(),
            parent: rel,
            name: entry.name,
            desired: relation.desired,
            source_kind: src_kind_obs,
            target_kind: tgt_kind_obs,
            source_early,
            target_early,
            comparison: if entry.omitted {
                Comparison::NotAssessed
            } else {
                entry.comparison
            },
        };

        let listed_cand = ListedCandidate {
            observed: ListedObserved::Entry(entry_cand),
            intent: ctx.intent,
            mode: listed_mode,
            relation,
        };
        let guard_demand = target.guard.demand(listed_cand);
        let facts = ListedFacts {
            source: src_kind.map(|k| ListedSideFacts {
                early: source_early.or_else(|| {
                    source_meta
                        .as_deref()
                        .map(diff_dirs_tree_inspect::EarlyFacts::from_acquired_metadata)
                }),
                kind: k,
                attributes: if guard_demand.source.attributes {
                    source_meta
                        .as_deref()
                        .map_or(Available::NotRequested, Available::Present)
                } else {
                    Available::NotRequested
                },
                literal_link: if guard_demand.source.literal_link {
                    source_link
                        .as_deref()
                        .map_or(Available::NotRequested, Available::Present)
                } else {
                    Available::NotRequested
                },
            }),
            target: tgt_kind.map(|k| ListedSideFacts {
                early: target_early.or_else(|| {
                    target_meta
                        .as_deref()
                        .map(diff_dirs_tree_inspect::EarlyFacts::from_acquired_metadata)
                }),
                kind: k,
                attributes: if guard_demand.target.attributes {
                    target_meta
                        .as_deref()
                        .map_or(Available::NotRequested, Available::Present)
                } else {
                    Available::NotRequested
                },
                literal_link: if guard_demand.target.literal_link {
                    target_link
                        .as_deref()
                        .map_or(Available::NotRequested, Available::Present)
                } else {
                    Available::NotRequested
                },
            }),
        };

        target.guard.check(listed_cand, facts).map_err(|source| {
            Failure::checked(diff_dirs_tree_inspect::Error::Refused {
                path: target.binding.target().join(&entry_rel),
                source,
            })
        })?;

        let action = selector.lower(ctx, entry_cand).map_err(|source| {
            Failure::checked(diff_dirs_tree_inspect::Error::Refused {
                path: target.binding.target().join(&entry_rel),
                source,
            })
        })?;

        // Check required execution inputs before applying any effect in this directory.
        if matches!(
            action,
            ListedAction::InstallLeaf { .. } | ListedAction::CollapseToLeaf { .. }
        ) && src_kind == Some(Kind::File)
        {
            source_meta
                .as_deref()
                .ok_or_else(|| {
                    Failure::invalid(
                        "require execution inputs",
                        &entry_rel,
                        "missing donor attributes",
                    )
                })?
                .modified()
                .map_err(|e| Failure::io("read source mtime", &source_root.join(&entry_rel), e))?;
        }

        out.push(ValidatedEntry {
            name: entry.name.to_os_string(),
            relation,
            action,
            source_kind: src_kind,
            target_kind: tgt_kind,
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
    target: &'a ListedTarget<'a, G>,
    selector: &'a Selector<'a, G>,
}

impl<G: ListedGuard> ObservationPolicy for ListedCensusPolicy<'_, G> {
    type Context = Context;

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> Result<RootAdmission<Self::Context>, PolicyError> {
        if root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new("coupled removal root is not a directory"));
        }
        Ok(RootAdmission::Enter {
            context: self.initial_ctx.clone(),
            sides: Sides::TARGET_ONLY,
        })
    }

    fn shape(
        &self,
        ctx: &Self::Context,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        let full_parent = join_rel(&self.base_rel, input.parent_rel);
        let full_rel = join_rel(&full_parent, Path::new(input.name));
        let relation = self.selector.relation(ctx, &full_rel);
        let tgt_kind = input.target_kind.present();

        let entry_cand = ListedEntryCandidate {
            source_root: self.source_root,
            target_root: self.target.binding.target(),
            parent: &full_parent,
            name: input.name,
            desired: None,
            source_kind: SourceObservation::NotRequested,
            target_kind: input.target_kind,
            source_early: None,
            target_early: input.early.target,
            comparison: Comparison::NotAssessed,
        };

        let listed_cand = ListedCandidate {
            observed: ListedObserved::Entry(entry_cand),
            intent: ctx.intent,
            mode: ListedMode::CoupledRemoval,
            relation,
        };
        let mut demands = self.target.guard.demand(listed_cand);
        if demands.source != Demand::NONE {
            return Err(PolicyError::new(
                "source demand for NotRequested census entry",
            ));
        }
        if cfg!(windows) && tgt_kind == Some(Kind::Symlink) {
            demands.target.attributes = true;
        }

        // Verify ownership right in `shape` / lowering — any unowned file or empty directory fails!
        let action = self
            .selector
            .lower(ctx, entry_cand)
            .map_err(|e| PolicyError::new(e.to_string()))?;

        let mut decision = ShapeDecision {
            assessment: Assessment::Omit,
            demands,
            default_descent: None,
        };
        if let Some(child_ctx) = action.child_context() {
            decision = decision.with_descent(Sides::TARGET_ONLY, child_ctx.clone());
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
    target: &ListedTarget<'_, G>,
    selector: &Selector<'_, G>,
) -> Result<(), Failure> {
    let policy = ListedCensusPolicy {
        base_rel: base_rel.to_path_buf(),
        initial_ctx: initial_ctx.clone(),
        source_root,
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
    .map_err(|e| Failure::io("preflight collapse", target_dir, io::Error::other(e)))?;

    while let Some(step) = walker
        .next_step()
        .map_err(|e| Failure::io("preflight collapse", target_dir, io::Error::other(e)))?
    {
        match step {
            Step::Group(visit) => {
                if let Some(obs) = visit.lane(0) {
                    let full_parent = join_rel(base_rel, obs.relative());
                    let ctx = obs.context();
                    run_census_guard_checks(
                        &obs,
                        ctx,
                        &full_parent,
                        source_root,
                        target,
                        selector,
                    )?;
                }
                visit.commit_default();
            }
            Step::Finish(_) => {}
            Step::Cleanup(cleanup) => {
                let path = target_dir.join(&cleanup.relative);
                if let Some(src) = cleanup.primary_error.source {
                    return Err(Failure::checked(match Arc::try_unwrap(src) {
                        Ok(err) => err,
                        Err(shared) => diff_dirs_tree_inspect::Error::Refused {
                            path,
                            source: shared.to_string().into(),
                        },
                    }));
                }
                return Err(Failure::checked(diff_dirs_tree_inspect::Error::Refused {
                    path,
                    source: cleanup.primary_error.message.into(),
                }));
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
    target: &ListedTarget<'_, G>,
    state: &mut LaneState<'_, G>,
    parent_scope: &mut ListedScope,
    validator: &RouteValidator,
) -> Result<Progress, Failure> {
    let policy = ListedCensusPolicy {
        base_rel: base_rel.to_path_buf(),
        initial_ctx: initial_ctx.clone(),
        source_root,
        target,
        selector: &state.selector,
    };

    struct RemoveFrame {
        scope: ListedScope,
        owned_node: NodeId,
        removed: bool,
    }

    let root_frame = RemoveFrame {
        scope: ListedScope::new(target_dir, None),
        owned_node: initial_ctx.owned_node.unwrap(),
        removed: false,
    };
    let mut walker: Walker<ListedCensusPolicy<'_, G>, Option<RemoveFrame>, ()> =
        Walker::bind_roots_with_config(
            policy,
            target_dir,
            vec![LaneSpec::with_state(target_dir, Some(root_frame), ())],
            WalkerConfig {
                input: DirectoryInput::TargetCensus,
                ..WalkerConfig::default()
            },
        )
        .map_err(|e| Failure::io("remove collapse tree", target_dir, io::Error::other(e)))?;

    let mut total: Result<Progress, Failure> = Ok(Progress::default());
    let mut retired_leaves: Vec<LeafId> = Vec::new();
    let mut retired_nodes: Vec<NodeId> = Vec::new();

    while let Some(step) = walker
        .next_step()
        .map_err(|e| Failure::io("remove collapse tree", target_dir, io::Error::other(e)))?
    {
        match step {
            Step::Group(mut visit) => {
                let sub_rel = visit.relative().to_path_buf();
                let full_parent = join_rel(base_rel, &sub_rel);
                let target_route = visit.target_route(0).cloned();
                let mut child_descents = Vec::new();
                let mut leaves_to_remove = Vec::new();
                let mut check_err: Option<Failure> = None;

                if let Some(obs) = visit.lane(0) {
                    let ctx = obs.context();
                    if let Err(f) = run_census_guard_checks(
                        &obs,
                        ctx,
                        &full_parent,
                        source_root,
                        target,
                        &state.selector,
                    ) {
                        check_err = Some(f);
                    } else {
                        for idx in 0..obs.len() {
                            let entry = obs.entry(idx);
                            let full_rel = join_rel(&full_parent, Path::new(entry.name));
                            let relation = state.selector.relation(ctx, &full_rel);
                            let tgt_kind = entry.target_kind().present().unwrap();
                            let tgt_meta =
                                entry.target.and_then(|t| t.attributes.present()).cloned();
                            if tgt_kind == Kind::Directory {
                                let child_ctx = obs
                                    .default_descent(idx)
                                    .expect("census dir descent")
                                    .context
                                    .clone();
                                let child_abs =
                                    target_dir.join(join_rel(&sub_rel, Path::new(entry.name)));
                                child_descents.push(ChildChoice {
                                    name: entry.name.to_os_string(),
                                    sides: Sides::TARGET_ONLY,
                                    context: child_ctx.clone(),
                                    state: Some(RemoveFrame {
                                        scope: ListedScope::new(&child_abs, None),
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
                    let frame = visit
                        .lane_state_mut(0)
                        .expect("state")
                        .as_mut()
                        .expect("frame");
                    frame.scope.attach_route(target_route);
                    let mut leaf_err: Option<Failure> = None;
                    for (leaf_abs, kind, meta, owned_leaf) in leaves_to_remove {
                        if let Err(f) = frame.scope.ensure_writable(validator) {
                            leaf_err = Some(f);
                            break;
                        }
                        match remove_leaf_at(&leaf_abs, kind, meta.as_ref(), &frame.scope) {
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
                        visit.fail_lane(
                            0,
                            LaneError::new("collapse_remove_leaf", &full_parent, msg),
                            0,
                        );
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
                    .map(|p| &mut p.scope)
                    .unwrap_or(parent_scope);
                let rm = (|| {
                    parent_sc.ensure_writable(validator)?;
                    remove_directory_at(&path, parent_sc)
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
                        finish.fail_finalization(
                            LaneError::new("collapse_rmdir", &finish.relative, msg),
                            0,
                        );
                    }
                }
                let end = if frame.removed {
                    ListedDirEnd::Removed
                } else {
                    ListedDirEnd::Retained
                };
                let ok = total.is_ok();
                total = frame.scope.finish(total, end, ok);
            }
            Step::Cleanup(mut cleanup) => {
                if let Some(frame) = cleanup.state.take() {
                    total = frame.scope.finish(total, ListedDirEnd::Retained, false);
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
    obs: &ObservedLane<'_, Context>,
    ctx: &Context,
    full_parent: &Path,
    source_root: &Path,
    target: &ListedTarget<'_, G>,
    selector: &Selector<'_, G>,
) -> Result<(), Failure> {
    for idx in 0..obs.len() {
        let entry = obs.entry(idx);
        let full_rel = join_rel(full_parent, Path::new(entry.name));
        let relation = selector.relation(ctx, &full_rel);
        let tgt_kind_obs = entry.target_kind();
        let tgt_kind = tgt_kind_obs.present();
        let target_early = entry.target.and_then(|t| t.early);
        let entry_cand = ListedEntryCandidate {
            source_root,
            target_root: target.binding.target(),
            parent: full_parent,
            name: entry.name,
            desired: None,
            source_kind: SourceObservation::NotRequested,
            target_kind: tgt_kind_obs,
            source_early: None,
            target_early,
            comparison: Comparison::NotAssessed,
        };
        let listed_cand = ListedCandidate {
            observed: ListedObserved::Entry(entry_cand),
            intent: ctx.intent,
            mode: ListedMode::CoupledRemoval,
            relation,
        };
        let demand = target.guard.demand(listed_cand);
        let tgt_meta = entry.target.and_then(|t| t.attributes.present());
        let tgt_link = entry.target.and_then(|t| t.literal_link.present());
        let facts = ListedFacts {
            source: None,
            target: tgt_kind.map(|k| ListedSideFacts {
                early: target_early.or_else(|| {
                    tgt_meta.map(diff_dirs_tree_inspect::EarlyFacts::from_acquired_metadata)
                }),
                kind: k,
                attributes: if demand.target.attributes {
                    tgt_meta.map_or(Available::NotRequested, Available::Present)
                } else {
                    Available::NotRequested
                },
                literal_link: if demand.target.literal_link {
                    tgt_link.map_or(Available::NotRequested, Available::Present)
                } else {
                    Available::NotRequested
                },
            }),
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

fn join_rel(base: &Path, sub: &Path) -> PathBuf {
    if base.as_os_str().is_empty() {
        sub.to_path_buf()
    } else if sub.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(sub)
    }
}
