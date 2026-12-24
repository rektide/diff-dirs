//! Program 2 — *Directory Linker* multi-layer peer union and contested-only Round 2
//! resolution built on `Walker::bind_peers_with_config`, sparse slot-cursor
//! `GroupVisit::correspondences_with`, and focused Round 2 manifests (`DeclaredDirectory::Focused`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};

use diff_dirs_tree_api::{
    Available, ChildChoice, CommitPlan, Comparison, ComparisonRecipe, CorrespondenceScratch,
    DeclaredRole, Demand, DirectoryInput, EarlyHints, Execution, Kind, LaneCommit, LaneOutcome,
    LaneSpec, NameAdmission, ObservationPolicy, PolicyError, RootAdmission, RootBinding,
    ShapeDecision, ShapeInput, SideDemands, SidePresence, Sides, SourceObservation, Step, Walker,
    WalkerConfig, WalkerError,
};

use crate::{build_focused_manifest, exact_comparison_bytes};

/// One peer layer (e.g., SDK, compiler tools, or sysroot) to link under a single prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerSpec {
    pub name: String,
    pub root: PathBuf,
    /// When `true`, failure or pruning in this layer withholds the stronger
    /// [`UniquenessClaim::UniqueInTrees`] guarantee.
    pub required: bool,
}

impl LayerSpec {
    pub fn required(name: impl Into<String>, root: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            root: root.into(),
            required: true,
        }
    }

    pub fn optional(name: impl Into<String>, root: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            root: root.into(),
            required: false,
        }
    }
}

/// Options controlling the Round 1 peer census.
#[derive(Clone, Copy, Debug, Default)]
pub struct LinkerOptions {
    /// When `false` (default), stop descending into a directory immediately when a peer
    /// layer shadows it with a non-directory leaf. When `true`, still inventory the hidden
    /// directory subtree.
    pub descend_shadowed_dirs: bool,
}

/// Strength of a single-owner leaf's uniqueness claim (Astra's missing-member distinction).
///
/// The absence of a layer from a sparse merged row `{A}` only means *"no view exposed here"*.
/// Upgrading that to *"unique in these trees"* requires complete listings with zero pruning on
/// every required layer (at the leaf's parent and all ancestors) AND zero failed required layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniquenessClaim {
    /// Every required layer completed without error and listed the enclosing route completely
    /// without declining/pruning names, proving no other required layer contains this path.
    UniqueInTrees,
    /// Only one layer exposed this path in the merged row, but at least one required layer
    /// pruned/declined names along the route or failed — absence from the row does NOT prove
    /// absence on disk.
    UniqueAmongExposedClaimsOnly,
}

/// A leaf claimed by exactly one exposed layer in Round 1 (never opened for content reads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SingleOwnerLeaf {
    pub path: PathBuf,
    pub owner: String,
    pub kind: Kind,
    pub uniqueness: UniquenessClaim,
}

/// Immediate directory-vs-leaf shadow conflict detected while the group is live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShadowConflict {
    pub path: PathBuf,
    pub dir_layers: Vec<String>,
    pub non_dir_layers: Vec<(String, Kind)>,
}

/// Non-directory kind mismatch (e.g., regular file vs symlink) at the same path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindCollision {
    pub path: PathBuf,
    pub claimants: Vec<(String, Kind)>,
}

/// A regular file claimed by two or more peer layers in Round 1 (candidate for Round 2
/// exact-byte classification).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContestedFile {
    pub path: PathBuf,
    /// Layer names in stable binding order; `claimants[0]` is used as Round 2 reference.
    pub claimants: Vec<String>,
}

/// A non-regular leaf (e.g., symlink) claimed by two or more layers with matching kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContestedOtherLeaf {
    pub path: PathBuf,
    pub kind: Kind,
    pub claimants: Vec<String>,
}

/// Record of a layer that failed during Round 1 census.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedLayer {
    pub layer: String,
    pub required: bool,
    pub detail: String,
}

/// Round 1 physical observation and sparse-merge telemetry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkerCensusMetrics {
    pub donor_listings: u64,
    pub donor_metadata_acquisitions: u64,
    pub target_listings: u64,
    pub target_metadata_acquisitions: u64,
    pub comparisons_evaluated: u64,
    pub comparison_bytes: u64,
    pub groups_presented: usize,
    pub rows_visited: usize,
    pub slot_probes: u64,
    pub emitted_row_members: u64,
    pub total_pruned_names: usize,
}

/// Round 1 multi-layer peer census result.
#[derive(Clone, Debug)]
pub struct LinkerCensus {
    pub layers: Vec<String>,
    pub single_owner_leaves: Vec<SingleOwnerLeaf>,
    pub shadow_conflicts: Vec<ShadowConflict>,
    pub kind_collisions: Vec<KindCollision>,
    pub contested_files: Vec<ContestedFile>,
    pub contested_other_leaves: Vec<ContestedOtherLeaf>,
    pub failed_layers: Vec<FailedLayer>,
    pub all_required_layers_completed: bool,
    pub metrics: LinkerCensusMetrics,
}

impl LinkerCensus {
    /// Look up one single-owner leaf by relative path.
    pub fn single_owner(&self, rel: impl AsRef<Path>) -> Option<&SingleOwnerLeaf> {
        let rel = rel.as_ref();
        self.single_owner_leaves.iter().find(|l| l.path == rel)
    }

    /// True if all single-owner leaves can be trusted as unique across the physical trees
    /// (zero failed required layers and zero pruned required layers).
    pub fn has_complete_tree_uniqueness(&self) -> bool {
        self.all_required_layers_completed
            && self
                .single_owner_leaves
                .iter()
                .all(|leaf| leaf.uniqueness == UniquenessClaim::UniqueInTrees)
    }
}

/// Classification of one contested regular file after Round 2 `exact_bytes()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverlapVerdict {
    /// Every claiming layer has byte-identical contents to the reference layer.
    ByteIdentical {
        reference_layer: String,
        matching_layers: Vec<String>,
    },
    /// At least one claiming layer differs in content bytes from the reference layer.
    ContentCollision {
        reference_layer: String,
        identical_to_reference: Vec<String>,
        differing_from_reference: Vec<String>,
    },
    /// Comparison could not reach a definitive verdict (failed, unresolved, or unsupported).
    Indeterminate {
        reference_layer: String,
        reason: String,
    },
}

/// Round 2 contested-only exact-byte resolution telemetry and verdicts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContestedResolutionReport {
    pub verdicts: BTreeMap<PathBuf, OverlapVerdict>,
    pub pairs_walked: usize,
    pub donor_listings: u64,
    pub target_listings: u64,
    pub comparisons_evaluated: u64,
    pub comparison_bytes: u64,
}

/// Errors returned by *Directory Linker*.
#[derive(Debug)]
pub enum LinkerError {
    InvalidInput(String),
    Walker(WalkerError),
    Round2Failed {
        reference: String,
        contender: String,
        detail: String,
    },
}

impl fmt::Display for LinkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "invalid linker input: {msg}"),
            Self::Walker(err) => write!(f, "walker error: {err}"),
            Self::Round2Failed {
                reference,
                contender,
                detail,
            } => write!(
                f,
                "Round 2 comparison ({reference} vs {contender}) failed: {detail}"
            ),
        }
    }
}

impl std::error::Error for LinkerError {}

impl From<WalkerError> for LinkerError {
    fn from(value: WalkerError) -> Self {
        Self::Walker(value)
    }
}

/// Run Round 1 multi-layer peer census across all layers with no exposure filter (exposing all names).
pub fn census_layers(
    layers: &[LayerSpec],
    options: LinkerOptions,
) -> Result<LinkerCensus, LinkerError> {
    census_layers_with_filter(layers, options, |_, _| true)
}

/// Run Round 1 multi-layer peer census with a per-layer exposure predicate `expose(layer_name, rel_path)`.
///
/// Returning `false` from `expose` causes `ObservationPolicy::names()` to prune that name on that
/// layer before `lstat`, exercising the missing-member vs. declined-exposure completeness boundary.
///
/// Uses [`Walker::bind_peers_with_config`] (zero donor root probes or syscalls) and
/// [`diff_dirs_tree_api::GroupVisit::correspondences_with`] with a single reused
/// [`CorrespondenceScratch`] across the entire traversal.
pub fn census_layers_with_filter<F>(
    layers: &[LayerSpec],
    options: LinkerOptions,
    expose: F,
) -> Result<LinkerCensus, LinkerError>
where
    F: Fn(&str, &Path) -> bool + Sync,
{
    if layers.is_empty() {
        return Err(LinkerError::InvalidInput(
            "at least one layer is required".to_owned(),
        ));
    }
    let mut seen_names = BTreeSet::new();
    for layer in layers {
        if !seen_names.insert(&layer.name) {
            return Err(LinkerError::InvalidInput(format!(
                "duplicate layer name '{}'",
                layer.name
            )));
        }
    }

    let layer_names: Vec<String> = layers.iter().map(|l| l.name.clone()).collect();
    let policy = LinkerCensusPolicy {
        layer_names: layer_names.clone(),
        expose,
    };

    let lane_specs: Vec<LaneSpec<(), ()>> = layers.iter().map(|l| LaneSpec::new(&l.root)).collect();
    let config = WalkerConfig {
        execution: Execution::Sequential,
        input: DirectoryInput::TargetCensus,
        ..WalkerConfig::default()
    };

    let mut walker = Walker::bind_peers_with_config(policy, lane_specs, config)?;
    let mut scratch = CorrespondenceScratch::new();

    // Track per-directory whether any required layer declined/pruned at least one name here
    // or at an enclosing ancestor directory.
    let mut dir_had_required_decline: BTreeMap<PathBuf, bool> = BTreeMap::new();
    let mut pending_single_owners: Vec<(PathBuf, PathBuf, String, Kind)> = Vec::new();
    let mut shadow_conflicts: Vec<ShadowConflict> = Vec::new();
    let mut kind_collisions: Vec<KindCollision> = Vec::new();
    let mut contested_files: Vec<ContestedFile> = Vec::new();
    let mut contested_other_leaves: Vec<ContestedOtherLeaf> = Vec::new();
    let mut failed_map: BTreeMap<usize, String> = BTreeMap::new();

    let mut rows_visited = 0usize;
    let mut total_pruned_names = 0usize;

    while let Some(step) = walker.next_step()? {
        match step {
            Step::Group(g) => {
                let rel = g.relative().to_path_buf();
                let parent_declined = rel
                    .parent()
                    .and_then(|p| dir_had_required_decline.get(p).copied())
                    .unwrap_or(false);

                let participating = g.participating_lanes();
                let mut local_required_declined = parent_declined;
                for &lane_id in &participating {
                    if let Some(obs) = g.lane(lane_id) {
                        let pruned = obs.pruned_names();
                        total_pruned_names += pruned;
                        if pruned > 0 && layers[lane_id].required {
                            local_required_declined = true;
                        }
                    }
                }
                dir_had_required_decline.insert(rel.clone(), local_required_declined);

                let mut per_lane_descents: BTreeMap<usize, Vec<ChildChoice<usize, (), ()>>> =
                    participating.iter().map(|&id| (id, Vec::new())).collect();

                {
                    let mut rows = g.correspondences_with(&participating, &mut scratch);
                    while let Some(row) = rows.next_row() {
                        rows_visited += 1;
                        let name = row.name();
                        let entry_rel = row.relative();

                        let mut dir_lanes: Vec<usize> = Vec::new();
                        let mut non_dir_lanes: Vec<(usize, Kind)> = Vec::new();

                        for (lane_id, entry) in row.members() {
                            let kind = match entry.target_kind() {
                                Available::Present(k) => k,
                                _ => continue,
                            };
                            if kind == Kind::Directory {
                                dir_lanes.push(lane_id);
                            } else {
                                non_dir_lanes.push((lane_id, kind));
                            }
                        }

                        if !dir_lanes.is_empty() && !non_dir_lanes.is_empty() {
                            // Immediate leaf-vs-directory shadow conflict!
                            shadow_conflicts.push(ShadowConflict {
                                path: entry_rel.to_path_buf(),
                                dir_layers: dir_lanes
                                    .iter()
                                    .map(|&id| layers[id].name.clone())
                                    .collect(),
                                non_dir_layers: non_dir_lanes
                                    .iter()
                                    .map(|&(id, k)| (layers[id].name.clone(), k))
                                    .collect(),
                            });
                            if options.descend_shadowed_dirs {
                                for &id in &dir_lanes {
                                    per_lane_descents
                                        .get_mut(&id)
                                        .expect("participating lane")
                                        .push(ChildChoice {
                                            name: name.to_os_string(),
                                            sides: Sides::TARGET_ONLY,
                                            context: id,
                                            state: (),
                                            acc: (),
                                        });
                                }
                            }
                            continue;
                        }

                        if !dir_lanes.is_empty() {
                            // Pure directory row: directories combine across participating layers.
                            for &id in &dir_lanes {
                                per_lane_descents
                                    .get_mut(&id)
                                    .expect("participating lane")
                                    .push(ChildChoice {
                                        name: name.to_os_string(),
                                        sides: Sides::TARGET_ONLY,
                                        context: id,
                                        state: (),
                                        acc: (),
                                    });
                            }
                            continue;
                        }

                        if non_dir_lanes.len() == 1 {
                            let (owner_lane, kind) = non_dir_lanes[0];
                            pending_single_owners.push((
                                rel.clone(),
                                entry_rel.to_path_buf(),
                                layers[owner_lane].name.clone(),
                                kind,
                            ));
                        } else if non_dir_lanes.len() >= 2 {
                            let first_kind = non_dir_lanes[0].1;
                            let all_same_kind = non_dir_lanes.iter().all(|&(_, k)| k == first_kind);
                            if !all_same_kind {
                                kind_collisions.push(KindCollision {
                                    path: entry_rel.to_path_buf(),
                                    claimants: non_dir_lanes
                                        .iter()
                                        .map(|&(id, k)| (layers[id].name.clone(), k))
                                        .collect(),
                                });
                            } else if first_kind == Kind::File {
                                contested_files.push(ContestedFile {
                                    path: entry_rel.to_path_buf(),
                                    claimants: non_dir_lanes
                                        .iter()
                                        .map(|&(id, _)| layers[id].name.clone())
                                        .collect(),
                                });
                            } else {
                                contested_other_leaves.push(ContestedOtherLeaf {
                                    path: entry_rel.to_path_buf(),
                                    kind: first_kind,
                                    claimants: non_dir_lanes
                                        .iter()
                                        .map(|&(id, _)| layers[id].name.clone())
                                        .collect(),
                                });
                            }
                        }
                    }
                }

                let plan = CommitPlan {
                    lanes: per_lane_descents
                        .into_iter()
                        .map(|(lane, child_descents)| LaneCommit {
                            lane,
                            child_descents,
                            extra_pruned_children: 0,
                        })
                        .collect(),
                };
                g.try_commit(plan)?;
            }
            Step::Finish(_) => {}
            Step::Cleanup(c) => {
                failed_map
                    .entry(c.lane)
                    .or_insert_with(|| c.primary_error.to_string());
            }
        }
    }

    let mut failed_layers = Vec::new();
    let mut all_required_layers_completed = true;
    for (lane_id, outcome) in walker.outcomes().iter().enumerate() {
        match outcome {
            LaneOutcome::Completed => {}
            LaneOutcome::Failed { primary, .. } => {
                if layers[lane_id].required {
                    all_required_layers_completed = false;
                }
                failed_layers.push(FailedLayer {
                    layer: layers[lane_id].name.clone(),
                    required: layers[lane_id].required,
                    detail: primary.to_string(),
                });
            }
            other => {
                if layers[lane_id].required {
                    all_required_layers_completed = false;
                }
                let detail = failed_map
                    .get(&lane_id)
                    .cloned()
                    .unwrap_or_else(|| format!("unexpected lane outcome: {other:?}"));
                failed_layers.push(FailedLayer {
                    layer: layers[lane_id].name.clone(),
                    required: layers[lane_id].required,
                    detail,
                });
            }
        }
    }

    let single_owner_leaves: Vec<SingleOwnerLeaf> = pending_single_owners
        .into_iter()
        .map(|(parent_dir, path, owner, kind)| {
            let declined_along_route = dir_had_required_decline
                .get(&parent_dir)
                .copied()
                .unwrap_or(false);
            let uniqueness = if all_required_layers_completed && !declined_along_route {
                UniquenessClaim::UniqueInTrees
            } else {
                UniquenessClaim::UniqueAmongExposedClaimsOnly
            };
            SingleOwnerLeaf {
                path,
                owner,
                kind,
                uniqueness,
            }
        })
        .collect();

    let wm = walker.metrics();
    let metrics = LinkerCensusMetrics {
        donor_listings: wm.observation.donor_listings,
        donor_metadata_acquisitions: wm.observation.donor_metadata_acquisitions,
        target_listings: wm.observation.target_listings,
        target_metadata_acquisitions: wm.observation.target_metadata_acquisitions,
        comparisons_evaluated: wm.observation.comparisons_evaluated,
        comparison_bytes: 0,
        groups_presented: wm.groups_presented,
        rows_visited,
        slot_probes: scratch.slot_probes(),
        emitted_row_members: scratch.emitted_members(),
        total_pruned_names,
    };

    Ok(LinkerCensus {
        layers: layer_names,
        single_owner_leaves,
        shadow_conflicts,
        kind_collisions,
        contested_files,
        contested_other_leaves,
        failed_layers,
        all_required_layers_completed,
        metrics,
    })
}

/// Run Round 2 exact-byte classification strictly on contested regular files discovered in Round 1.
///
/// Groups contested regular paths by `(reference_layer, contender_layer)` (choosing the first
/// claimant of each contested path as reference), constructs a `DirectoryInput::Manifest`
/// (`DeclaredDirectory::Focused`) map with `FocusedEntry::route_only` ancestor prefixes and
/// `FocusedEntry::endpoint` contested leaves, and compares them with
/// `ComparisonRecipe::exact_bytes()`. Single-owner leaves are NEVER opened.
pub fn resolve_contested_round2(
    census: &LinkerCensus,
    layers: &[LayerSpec],
) -> Result<ContestedResolutionReport, LinkerError> {
    let layer_roots: BTreeMap<&str, &Path> = layers
        .iter()
        .map(|l| (l.name.as_str(), l.root.as_path()))
        .collect();

    // Group contested paths by `(reference_layer, contender_layer)`.
    let mut pair_paths: BTreeMap<(String, String), BTreeSet<PathBuf>> = BTreeMap::new();
    for contested in &census.contested_files {
        if contested.claimants.len() < 2 {
            continue;
        }
        let reference = &contested.claimants[0];
        for contender in &contested.claimants[1..] {
            pair_paths
                .entry((reference.clone(), contender.clone()))
                .or_default()
                .insert(contested.path.clone());
        }
    }

    let mut report = ContestedResolutionReport::default();
    // `(path, contender_name) -> Comparison`
    let mut per_contender_verdicts: BTreeMap<(PathBuf, String), Comparison> = BTreeMap::new();

    for ((ref_name, cont_name), paths) in &pair_paths {
        let ref_root = *layer_roots.get(ref_name.as_str()).ok_or_else(|| {
            LinkerError::InvalidInput(format!("missing root for reference layer '{ref_name}'"))
        })?;
        let cont_root = *layer_roots.get(cont_name.as_str()).ok_or_else(|| {
            LinkerError::InvalidInput(format!("missing root for contender layer '{cont_name}'"))
        })?;

        let focused_manifest = build_focused_manifest(paths.iter().cloned());
        let policy = ContestedExactPolicy {
            target_leaves: paths.clone(),
        };
        let config = WalkerConfig {
            execution: Execution::Sequential,
            input: DirectoryInput::Manifest(focused_manifest),
            ..WalkerConfig::default()
        };

        let mut walker: Walker<ContestedExactPolicy, (), ()> = Walker::bind_roots_with_config(
            policy,
            ref_root,
            vec![LaneSpec::new(cont_root)],
            config,
        )?;

        let mut fatal: Option<String> = None;

        loop {
            let mut abort_msg: Option<String> = None;
            match walker.next_step()? {
                None => break,
                Some(Step::Group(g)) => {
                    if g.has_unwinding_lanes() {
                        let detail = g
                            .first_unwinding_error_message()
                            .unwrap_or_else(|| "lane failed during contested Round 2".to_owned());
                        abort_msg = Some(detail.clone());
                        fatal = Some(detail);
                    } else {
                        if let Some(obs) = g.lane(0) {
                            for i in 0..obs.len() {
                                let entry = obs.entry(i);
                                if entry.declared_role != Some(DeclaredRole::Endpoint)
                                    || !paths.contains(entry.rel)
                                {
                                    continue;
                                }
                                report.comparison_bytes = report
                                    .comparison_bytes
                                    .saturating_add(exact_comparison_bytes(&entry));
                                per_contender_verdicts.insert(
                                    (entry.rel.to_path_buf(), cont_name.clone()),
                                    entry.comparison,
                                );
                            }
                        }
                        g.commit_default();
                    }
                }
                Some(Step::Finish(_)) => {}
                Some(Step::Cleanup(c)) => {
                    if fatal.is_none() {
                        fatal = Some(c.primary_error.to_string());
                    }
                }
            }
            if let Some(msg) = abort_msg {
                walker.abort_all(msg);
            }
        }

        if let Some(detail) = fatal {
            return Err(LinkerError::Round2Failed {
                reference: ref_name.clone(),
                contender: cont_name.clone(),
                detail,
            });
        }
        if !matches!(walker.lane_outcome(0), Some(LaneOutcome::Completed)) {
            return Err(LinkerError::Round2Failed {
                reference: ref_name.clone(),
                contender: cont_name.clone(),
                detail: format!(
                    "unexpected Round 2 lane outcome: {:?}",
                    walker.lane_outcome(0)
                ),
            });
        }

        let wm = walker.metrics();
        report.pairs_walked += 1;
        report.donor_listings += wm.observation.donor_listings;
        report.target_listings += wm.observation.target_listings;
        report.comparisons_evaluated += wm.observation.comparisons_evaluated;
    }

    for contested in &census.contested_files {
        if contested.claimants.len() < 2 {
            continue;
        }
        let reference_layer = contested.claimants[0].clone();
        let mut identical = Vec::new();
        let mut differing = Vec::new();
        let mut indeterminate_reason: Option<String> = None;

        for contender in &contested.claimants[1..] {
            match per_contender_verdicts
                .get(&(contested.path.clone(), contender.clone()))
                .copied()
            {
                Some(Comparison::Equal) => identical.push(contender.clone()),
                Some(Comparison::Different) => differing.push(contender.clone()),
                Some(other) => {
                    indeterminate_reason =
                        Some(format!("contender '{contender}' returned {other:?}"));
                }
                None => {
                    indeterminate_reason = Some(format!(
                        "contender '{contender}' was not reached during Round 2"
                    ));
                }
            }
        }

        let verdict = if let Some(reason) = indeterminate_reason {
            OverlapVerdict::Indeterminate {
                reference_layer,
                reason,
            }
        } else if differing.is_empty() {
            OverlapVerdict::ByteIdentical {
                reference_layer,
                matching_layers: identical,
            }
        } else {
            OverlapVerdict::ContentCollision {
                reference_layer,
                identical_to_reference: identical,
                differing_from_reference: differing,
            }
        };
        report.verdicts.insert(contested.path.clone(), verdict);
    }

    Ok(report)
}

struct LinkerCensusPolicy<F> {
    layer_names: Vec<String>,
    expose: F,
}

impl<F> ObservationPolicy for LinkerCensusPolicy<F>
where
    F: Fn(&str, &Path) -> bool + Sync,
{
    // 0.13.0 note: `names()` receives `&Self::Context` rather than `lane: usize`, so a
    // per-layer filter carries the lane index inside `Context`.
    type Context = usize;

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<usize>, PolicyError> {
        if root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new(format!(
                "layer root {} must be a real directory (got {:?})",
                root.target_root.display(),
                root.target_kind
            )));
        }
        Ok(RootAdmission::Enter {
            context: root.lane,
            sides: Sides::TARGET_ONLY,
        })
    }

    fn names(
        &self,
        lane: &usize,
        parent: &Path,
        name: &OsStr,
        presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        if !presence.target {
            return NameAdmission::Prune;
        }
        let rel = if parent.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            parent.join(name)
        };
        if (self.expose)(&self.layer_names[*lane], &rel) {
            NameAdmission::Observe
        } else {
            NameAdmission::Prune
        }
    }

    fn shape(
        &self,
        lane: &usize,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<usize>, PolicyError> {
        let mut decision = ShapeDecision::omit();
        if input.target_kind == Available::Present(Kind::Directory) {
            decision = decision.with_descent(Sides::TARGET_ONLY, *lane);
        }
        Ok(decision)
    }
}

struct ContestedExactPolicy {
    target_leaves: BTreeSet<PathBuf>,
}

impl ObservationPolicy for ContestedExactPolicy {
    type Context = ();

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        if root.source_kind != Some(Kind::Directory) || root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new(
                "contested Round 2 requires real directory roots",
            ));
        }
        Ok(RootAdmission::Enter {
            context: (),
            sides: Sides::BOTH,
        })
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let rel = if input.parent_rel.as_os_str().is_empty() {
            PathBuf::from(input.name)
        } else {
            input.parent_rel.join(input.name)
        };
        let src_kind = match input.source_kind {
            SourceObservation::Observed(Available::Present(k)) => Some(k),
            _ => None,
        };
        match (src_kind, input.target_kind) {
            (Some(Kind::Directory), Available::Present(Kind::Directory)) => {
                Ok(ShapeDecision::omit().with_descent(Sides::BOTH, ()))
            }
            (Some(Kind::File), Available::Present(Kind::File))
                if self.target_leaves.contains(&rel) =>
            {
                Ok(ShapeDecision::compare(
                    ComparisonRecipe::exact_bytes(),
                    SideDemands {
                        source: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                        target: Demand {
                            attributes: true,
                            literal_link: false,
                            xattrs: None,
                        },
                    },
                ))
            }
            _ => Ok(ShapeDecision::omit()),
        }
    }
}
