//! Streaming `StreamScope` attached directly as `Walker`'s `S` frame state.
//!
//! Handles:
//! - `Visible` (paired existing directory)
//! - `VisibleDirect` (direct absent `CreateDir` subtree with zero unnecessary `0700` chmod churn)
//! - `LazyConditional` (parent-linked `CreateIfNeeded` ancestor chain)
//! - `ExpandStage` (non-destructive leaf -> directory replacement)
//! - `RemoveDir` (target-only bottom-up directory removal)
//! - `PrivateStage` (clean extension hook for Slice 4 Tier 1 / Tier 2 private publication)
//! - `Collapse` (bounded read-only preflight + bottom-up removal on the exact same `Walker`)

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diff_dirs_tree_compare::{
    CommitPlan, LaneCommit, LaneError, LaneOutcome, LaneSpec, Step, Walker, WalkerConfig,
};
use diff_dirs_tree_inspect::observation::{
    Available, EarlyHints, NameAdmission, ObservationPolicy, PolicyError, RootAdmission,
    RootBinding, ShapeDecision, ShapeInput, SidePresence, Sides,
};
use diff_dirs_tree_inspect::{
    AdmittedRoute, DonorSharingCache, InodeRelation, Kind, ObservationResources, RouteValidation,
    SharingUnknownReason, SharingVerdict, XattrSet, probe_pair_inode_relation_fresh,
    probe_pair_sharing_verify_repaired,
};

use crate::model::{CopyPolicy, Policy, Progress};
use crate::{Postcheck, kernel, platform};

use super::policy::{
    BoundAction, CreateMode, DesiredXattrs, EffectError, EffectPolicy, FailureDisposition,
    LeafPayload, PublicationPolicy, ReplaceMode, SelectionReceipt, SharingAccounting,
    SharingRenewalPlan, XattrSyncPolicy,
};

/// Optional deterministic fault-injection hooks for streaming tests.
///
/// Default (`StreamFaults::none()` / `Default::default()`) is completely inert:
/// zero heap allocation, zero atomic refcount churn on clone, and zero mutex locks
/// on the hot write/clone/finalize/cleanup paths.
#[derive(Clone, Debug, Default)]
pub struct StreamFaults {
    inner: Option<Arc<Mutex<StreamFaultState>>>,
}

#[derive(Debug, Default)]
struct StreamFaultState {
    fail_write: BTreeMap<PathBuf, String>,
    fail_clone: BTreeMap<PathBuf, String>,
    fail_publish: BTreeMap<PathBuf, String>,
    fail_finalize: BTreeMap<PathBuf, String>,
    fail_cleanup: BTreeMap<PathBuf, String>,
    fail_wrapper_cleanup: BTreeMap<PathBuf, String>,
}

impl StreamFaults {
    /// Inert zero-cost fault injector (no `Arc`, no `Mutex`, no allocations).
    pub const fn none() -> Self {
        Self { inner: None }
    }

    /// Active fault injector handle for deterministic test fault injection.
    pub fn new() -> Self {
        Self {
            inner: Some(Arc::new(Mutex::new(StreamFaultState::default()))),
        }
    }

    fn active_inner(&self) -> &Arc<Mutex<StreamFaultState>> {
        self.inner.as_ref().expect(
            "cannot inject faults into StreamFaults::none(); construct with StreamFaults::new()",
        )
    }

    pub fn inject_write_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.active_inner()
            .lock()
            .expect("fault lock")
            .fail_write
            .insert(rel.into(), msg.into());
    }

    pub fn inject_clone_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.active_inner()
            .lock()
            .expect("fault lock")
            .fail_clone
            .insert(rel.into(), msg.into());
    }

    pub fn inject_publish_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.active_inner()
            .lock()
            .expect("fault lock")
            .fail_publish
            .insert(rel.into(), msg.into());
    }

    pub fn inject_finalize_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.active_inner()
            .lock()
            .expect("fault lock")
            .fail_finalize
            .insert(rel.into(), msg.into());
    }

    pub fn inject_cleanup_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.active_inner()
            .lock()
            .expect("fault lock")
            .fail_cleanup
            .insert(rel.into(), msg.into());
    }

    pub fn inject_wrapper_cleanup_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.active_inner()
            .lock()
            .expect("fault lock")
            .fail_wrapper_cleanup
            .insert(rel.into(), msg.into());
    }

    #[inline]
    fn check_write(&self, rel: &Path) -> Result<(), EffectError> {
        let Some(inner) = &self.inner else {
            return Ok(());
        };
        if let Some(msg) = inner
            .lock()
            .expect("fault lock")
            .fail_write
            .get(rel)
            .cloned()
        {
            return Err(EffectError::injected("write", rel, msg));
        }
        Ok(())
    }

    #[inline]
    fn check_clone(&self, rel: &Path) -> Result<(), EffectError> {
        let Some(inner) = &self.inner else {
            return Ok(());
        };
        if let Some(msg) = inner
            .lock()
            .expect("fault lock")
            .fail_clone
            .get(rel)
            .cloned()
        {
            return Err(EffectError::injected("clone", rel, msg));
        }
        Ok(())
    }

    #[inline]
    fn check_publish(&self, rel: &Path) -> Result<(), EffectError> {
        let Some(inner) = &self.inner else {
            return Ok(());
        };
        if let Some(msg) = inner
            .lock()
            .expect("fault lock")
            .fail_publish
            .get(rel)
            .cloned()
        {
            return Err(EffectError::injected("publish", rel, msg));
        }
        Ok(())
    }

    #[inline]
    fn check_finalize(&self, rel: &Path) -> Result<(), EffectError> {
        let Some(inner) = &self.inner else {
            return Ok(());
        };
        if let Some(msg) = inner
            .lock()
            .expect("fault lock")
            .fail_finalize
            .get(rel)
            .cloned()
        {
            return Err(EffectError::injected("finalize", rel, msg));
        }
        Ok(())
    }

    #[inline]
    fn check_cleanup(&self, rel: &Path) -> Result<(), EffectError> {
        let Some(inner) = &self.inner else {
            return Ok(());
        };
        if let Some(msg) = inner
            .lock()
            .expect("fault lock")
            .fail_cleanup
            .get(rel)
            .cloned()
        {
            return Err(EffectError::injected("cleanup", rel, msg));
        }
        Ok(())
    }

    #[inline]
    fn check_wrapper_cleanup(&self, rel: &Path) -> Result<(), EffectError> {
        let Some(inner) = &self.inner else {
            return Ok(());
        };
        if let Some(msg) = inner
            .lock()
            .expect("fault lock")
            .fail_wrapper_cleanup
            .get(rel)
            .cloned()
        {
            return Err(EffectError::injected("remove_private_wrapper", rel, msg));
        }
        Ok(())
    }
}

/// Execution options attached to each writer lane's [`StreamScope`].
#[derive(Clone, Debug)]
pub struct ScopeOptions {
    pub copy_policy: CopyPolicy,
    pub publication: PublicationPolicy,
    pub postcheck: Postcheck,
    pub xattr_policy: XattrSyncPolicy,
    /// Opt-in flag to conform extended attributes on an already-existing target root directory
    /// at [`SyncStream::bind`](super::SyncStream::bind) / `Step::Finish`.
    ///
    /// Defaults to `false` so existing workspace/container roots used only for routing (e.g.
    /// selecting `cache/` inside a workspace) never have their own xattrs silently mutated or
    /// wiped. Absent target roots created fresh still inherit donor root xattrs automatically
    /// whenever `xattr_policy` is enabled.
    pub conform_existing_root_xattrs: bool,
    pub faults: StreamFaults,
}

impl Default for ScopeOptions {
    fn default() -> Self {
        Self {
            copy_policy: CopyPolicy::Copy,
            publication: PublicationPolicy::VisibleDirect,
            postcheck: Postcheck::None,
            xattr_policy: XattrSyncPolicy::Disabled,
            conform_existing_root_xattrs: false,
            faults: StreamFaults::none(),
        }
    }
}

impl ScopeOptions {
    pub fn with_xattr_policy(mut self, policy: XattrSyncPolicy) -> Self {
        self.xattr_policy = policy;
        self
    }

    pub fn with_conform_existing_root_xattrs(mut self, enabled: bool) -> Self {
        self.conform_existing_root_xattrs = enabled;
        self
    }
}

/// Optional phase-diagnostics context carried on `StreamScope` without altering
/// the public struct fields of [`ScopeOptions`]. Zero-sized when `phase-diagnostics` is off.
#[derive(Clone, Default)]
struct ScopePhases {
    #[cfg(feature = "phase-diagnostics")]
    inner: Option<diff_dirs_measure_phases::PhaseContext>,
}

impl std::fmt::Debug for ScopePhases {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        #[cfg(feature = "phase-diagnostics")]
        {
            f.debug_tuple("ScopePhases")
                .field(&self.inner.is_some())
                .finish()
        }
        #[cfg(not(feature = "phase-diagnostics"))]
        {
            f.debug_tuple("ScopePhases").field(&false).finish()
        }
    }
}

impl ScopePhases {
    #[inline]
    fn as_phases(&self) -> kernel::Phases<'_> {
        #[cfg(feature = "phase-diagnostics")]
        {
            kernel::Phases::new(self.inner.as_ref())
        }
        #[cfg(not(feature = "phase-diagnostics"))]
        {
            kernel::Phases::NONE
        }
    }

    #[cfg(all(feature = "phase-diagnostics", feature = "parallel"))]
    #[inline]
    fn worker_context(&self) -> Option<diff_dirs_measure_phases::PhaseContext> {
        self.inner.as_ref().map(|ctx| {
            if let Some(index) = rayon::current_thread_index() {
                ctx.for_worker(index)
            } else {
                ctx.clone()
            }
        })
    }
}

/// Accumulated per-scope accounting folded postorder into parent scopes / lane totals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeAccounting {
    pub progress: Progress,
    /// Total local filesystem operations that succeeded inside this scope (both visible
    /// operations and provisional operations inside `PrivateStage`/`ExpandStage`, whether
    /// later published or discarded on unwind).
    ///
    /// Conservation invariant:
    /// `local_completed == visible_completed + provisional_completed + unpublished_aborted`.
    pub local_completed: usize,
    /// Honest count of visible completed filesystem operations (0 for unpublished private stages!).
    pub visible_completed: usize,
    /// Locally completed operations currently held inside an unpublished `PrivateStage` /
    /// `ExpandStage` (transfers to `visible_completed` on publication or `unpublished_aborted`
    /// on unwind; always `0` on terminal reports).
    pub provisional_completed: usize,
    /// Locally completed operations inside an unpublished `PrivateStage` / `ExpandStage` that
    /// were discarded on failure/unwind without becoming visible.
    pub unpublished_aborted: usize,
    /// Count of `PrivateStage` / `ExpandStage` roots whose publication rename succeeded
    /// (preserved even when post-publication Tier 2 wrapper `rmdir` subsequently fails).
    pub published_roots: usize,
    /// Count of shared `CreateIfNeeded` (`LazyAncestor`) coordinates materialized once on
    /// their owning ancestor coordinate.
    pub lazy_ancestors_materialized: usize,
    /// Finalized immediate namespace actions encountered (including materialized or attempted
    /// conditional ancestors once descendant work needed them).
    pub planned: u64,
    /// Bounded policy outcome counters (`deviated`, `retained`, `excluded`; `satisfied` is
    /// populated from terminal lane disposition in `StreamLaneReport` / `facade::Report`).
    pub policy: Policy,
    /// Count of required child descents explicitly abandoned by the caller via
    /// `prune_pending_children` / `extra_pruned_children`, tracked separately from intentional
    /// policy exclusions (`policy.excluded`). Nonzero abandonment prevents `policy.satisfied`.
    pub caller_pruned_children: usize,
    pub renewed_owned: usize,
    pub staging_slots_created: usize,
    pub retained_permissions_set: u64,
    pub xattrs_conformed: u64,
    /// Structured pairwise Btrfs extent-sharing observation, privacy, and repair accounting
    /// (`None` when sharing is disabled or no equal regular files were probed — zero heap
    /// allocations on the default path).
    pub sharing: Option<Box<SharingAccounting>>,
}

impl ScopeAccounting {
    #[inline]
    pub fn sharing(&self) -> Option<&SharingAccounting> {
        self.sharing.as_deref()
    }

    #[inline]
    pub(crate) fn sharing_mut(&mut self) -> &mut SharingAccounting {
        self.sharing.get_or_insert_with(Default::default)
    }

    pub fn merge_from(&mut self, other: &Self) {
        self.progress += other.progress.clone();
        self.local_completed += other.local_completed;
        self.visible_completed += other.visible_completed;
        self.provisional_completed += other.provisional_completed;
        self.unpublished_aborted += other.unpublished_aborted;
        self.published_roots += other.published_roots;
        self.lazy_ancestors_materialized += other.lazy_ancestors_materialized;
        self.planned += other.planned;
        self.policy += other.policy.clone();
        self.caller_pruned_children += other.caller_pruned_children;
        self.renewed_owned += other.renewed_owned;
        self.staging_slots_created += other.staging_slots_created;
        self.retained_permissions_set += other.retained_permissions_set;
        self.xattrs_conformed += other.xattrs_conformed;
        if let Some(other_sharing) = &other.sharing {
            self.sharing_mut().merge_from(other_sharing);
        }
    }

    /// Merge only non-visible disposition receipts (`local_completed`, `unpublished_aborted`,
    /// `planned`, `policy`, `staging_slots_created`, `lazy_ancestors_materialized`, and any
    /// sharing observations/attempts) without transferring visible progress or `visible_completed`.
    pub(crate) fn merge_aborted_disposition(&mut self, other: &Self) {
        self.local_completed += other.local_completed;
        self.unpublished_aborted += other.unpublished_aborted + other.provisional_completed;
        self.planned += other.planned;
        self.policy += other.policy.clone();
        self.caller_pruned_children += other.caller_pruned_children;
        self.staging_slots_created += other.staging_slots_created;
        self.lazy_ancestors_materialized += other.lazy_ancestors_materialized;
        if let Some(other_sharing) = &other.sharing {
            self.sharing_mut().merge_from(other_sharing);
        }
    }
}

/// Shared lazy write-access lease back to the nearest existing enclosing `StreamScope`
/// (e.g. a `0550` `Visible` parent) so a `LazyAncestor` chain only probes/relaxes that
/// parent on the first actual descendant materialization, performing 0 `lstat`s and
/// 0 `chmod`s for unmatched `CreateIfNeeded` branches.
#[derive(Debug)]
struct SharedWriteLease {
    physical_path: PathBuf,
    relative: PathBuf,
    access: WriteAccess,
    relax_chmod_pending_credit: bool,
}

impl SharedWriteLease {
    fn ensure_writable(&mut self, phases: kernel::Phases<'_>) -> Result<(), EffectError> {
        match self.access {
            WriteAccess::Writable | WriteAccess::Relaxed(_) => return Ok(()),
            WriteAccess::Unchecked => {}
        }
        let meta = phases
            .operation(kernel::effect::OBSERVE_METADATA, || {
                fs::symlink_metadata(&self.physical_path)
            })
            .map_err(|e| EffectError::from_io("stat_dir", &self.relative, &e))?;
        let orig = meta.permissions();
        let writable = platform::writable(orig.clone(), true);
        if !platform::same_permissions(&orig, &writable) {
            phases
                .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                    fs::set_permissions(&self.physical_path, writable)
                })
                .map_err(|e| EffectError::from_io("relax_dir", &self.relative, &e))?;
            self.access = WriteAccess::Relaxed(orig);
            self.relax_chmod_pending_credit = true;
        } else {
            self.access = WriteAccess::Writable;
        }
        Ok(())
    }
}

/// Parent-linked lazy ancestor node for streaming `CreateIfNeeded`.
///
/// Materializes uncreated ancestors top-down only when the first actual child write
/// occurs inside the conditional subtree, and holds its own materialization receipt
/// so the owning ancestor coordinate credits creation **exactly once** independent of
/// which or how many descendant roots triggered it.
#[derive(Debug)]
pub struct LazyAncestor {
    pub parent: Option<Arc<Mutex<LazyAncestor>>>,
    parent_lease: Option<Arc<Mutex<SharedWriteLease>>>,
    pub parent_route: Option<Arc<AdmittedRoute>>,
    pub physical_path: PathBuf,
    pub desired_mode: Option<u32>,
    pub desired_xattrs: Option<Box<DesiredXattrs>>,
    pub materialized: bool,
    pub attempted: bool,
    pub materialized_used_chmod: bool,
    pub credited: bool,
    pub needs_deferred_finalize: bool,
    pub inside_private: bool,
    cached_umask: Option<u32>,
}

impl LazyAncestor {
    pub fn new(
        parent: Option<Arc<Mutex<LazyAncestor>>>,
        parent_route: Option<Arc<AdmittedRoute>>,
        physical_path: PathBuf,
        desired_mode: Option<u32>,
        inside_private: bool,
    ) -> Arc<Mutex<Self>> {
        Self::new_with_umask(
            parent,
            None,
            parent_route,
            physical_path,
            desired_mode,
            None,
            inside_private,
            read_process_umask(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_with_umask(
        parent: Option<Arc<Mutex<LazyAncestor>>>,
        parent_lease: Option<Arc<Mutex<SharedWriteLease>>>,
        parent_route: Option<Arc<AdmittedRoute>>,
        physical_path: PathBuf,
        desired_mode: Option<u32>,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        inside_private: bool,
        cached_umask: Option<u32>,
    ) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            parent,
            parent_lease,
            parent_route,
            physical_path,
            desired_mode,
            desired_xattrs,
            materialized: false,
            attempted: false,
            materialized_used_chmod: false,
            credited: false,
            needs_deferred_finalize: desired_mode.is_some_and(needs_deferred_dir_mode),
            inside_private,
            cached_umask,
        }))
    }

    pub fn is_materialized(node: &Arc<Mutex<Self>>) -> bool {
        node.lock().expect("lazy lock").materialized
    }

    /// Materialize this ancestor and any unmaterialized parents top-down.
    /// Returns `(dirs_created, chmods_done, visible_credit)` for direct callers, while
    /// preserving each node's own uncredited receipt so its owning `ScopeKind::LazyConditional`
    /// scope claims credit exactly once on `Step::Finish` / `Step::Cleanup`.
    pub fn ensure_materialized(node: &Arc<Mutex<Self>>) -> Result<(u64, u64, usize), EffectError> {
        Self::ensure_materialized_with_phases(node, kernel::Phases::NONE)
    }

    pub(crate) fn ensure_materialized_with_phases(
        node: &Arc<Mutex<Self>>,
        phases: kernel::Phases<'_>,
    ) -> Result<(u64, u64, usize), EffectError> {
        let parent = {
            let guard = node.lock().expect("lazy lock");
            if guard.materialized {
                return Ok((0, 0, 0));
            }
            guard.parent.clone()
        };
        let (mut dirs, mut chmods, mut visible) = (0u64, 0u64, 0usize);
        if let Some(p) = parent {
            let (d, c, v) = Self::ensure_materialized_with_phases(&p, phases)?;
            dirs += d;
            chmods += c;
            visible += v;
        }
        let mut guard = node.lock().expect("lazy lock");
        if !guard.materialized {
            guard.attempted = true;
            if let Some(lease) = guard.parent_lease.as_ref() {
                lease
                    .lock()
                    .expect("parent write lease lock")
                    .ensure_writable(phases)?;
            }
            let (used_chmod, deferred) = match guard.desired_mode {
                Some(mode) => {
                    create_dir_direct(&guard.physical_path, mode, guard.cached_umask, phases)?
                }
                None => {
                    phases
                        .operation(kernel::effect::EFFECT_CREATE_DIRECTORY, || {
                            fs::create_dir(&guard.physical_path)
                        })
                        .map_err(|e| EffectError::from_io("mkdir", &guard.physical_path, &e))?;
                    (false, false)
                }
            };
            if let Some(desired) = guard.desired_xattrs.as_deref()
                && let Err(mut err) = apply_xattrs_with_policy(
                    &guard.physical_path,
                    &guard.physical_path,
                    &desired.xattrs,
                    desired.policy,
                    false,
                )
            {
                if let Err(rm_err) = phases
                    .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                        fs::remove_dir(&guard.physical_path)
                    })
                    && rm_err.kind() != io::ErrorKind::NotFound
                {
                    err.push_secondary(EffectError::from_io(
                        "cleanup_lazy_dir",
                        &guard.physical_path,
                        &rm_err,
                    ));
                }
                return Err(err);
            }
            guard.materialized_used_chmod = used_chmod;
            guard.needs_deferred_finalize = deferred;
            guard.materialized = true;
            if let Some(route) = &guard.parent_route {
                route.note_child_mutation();
            }
            dirs += 1;
            chmods += u64::from(used_chmod);
            visible += 1;
        }
        Ok((dirs, chmods, visible))
    }

    /// Claim this ancestor's own attempt/materialization receipt once on its owning scope
    /// (`Step::Finish` or `Step::Cleanup`). Returns `(attempted, materialized, used_chmod)`.
    pub(crate) fn take_receipt(node: &Arc<Mutex<Self>>) -> (bool, bool, bool) {
        let mut guard = node.lock().expect("lazy lock");
        if guard.credited {
            return (false, false, false);
        }
        guard.credited = true;
        (
            guard.attempted,
            guard.materialized,
            guard.materialized_used_chmod,
        )
    }

    /// Non-consuming peek of this ancestor's uncredited materialization receipt for mid-stream
    /// snapshots. Returns `(attempted, materialized, used_chmod)` while `!credited`, and
    /// `(false, false, false)` once [`Self::take_receipt`] has folded credit onto the scope.
    pub(crate) fn peek_uncredited_receipt(node: &Arc<Mutex<Self>>) -> (bool, bool, bool) {
        let guard = node.lock().expect("lazy lock");
        if guard.credited {
            return (false, false, false);
        }
        (
            guard.attempted,
            guard.materialized,
            guard.materialized_used_chmod,
        )
    }
}

/// Extension hook for Slice 4's optional Tier 1 (`0700` sibling) / Tier 2 (`0700` wrapper)
/// private root publication.
#[derive(Clone, Debug)]
pub enum PrivateStageLayout {
    /// Tier 1: exclusive sibling directory inside an already-private (`0700`) parent.
    Sibling { stage_path: PathBuf },
    /// Tier 2: exclusive `0700` wrapper directory holding the owner-writable root inside.
    Wrapper {
        wrapper_path: PathBuf,
        root_path: PathBuf,
    },
}

/// State for a two-tier `PrivateStage` root (Tier 1 `0700` sibling or Tier 2 `0700` wrapper).
#[derive(Clone, Debug)]
pub struct PrivateStageState {
    pub layout: PrivateStageLayout,
    pub final_path: PathBuf,
    pub desired_mode: u32,
    /// Whether `desired_mode` must be applied via `chmod` before `atomic_noreplace_rename`.
    pub needs_deferred_finalize: bool,
    /// Set to `true` immediately once `atomic_noreplace_rename` succeeds so that a subsequent
    /// Tier 2 empty-wrapper removal failure preserves already-transferred `visible_completed`
    /// credit and NEVER deletes `final_path`.
    pub published: bool,
    pub staged: ScopeAccounting,
}

impl PrivateStageState {
    pub fn active_dir(&self) -> &Path {
        match &self.layout {
            PrivateStageLayout::Sibling { stage_path } => stage_path,
            PrivateStageLayout::Wrapper { root_path, .. } => root_path,
        }
    }

    pub fn cleanup_root(&self) -> &Path {
        match &self.layout {
            PrivateStageLayout::Sibling { stage_path } => stage_path,
            PrivateStageLayout::Wrapper { wrapper_path, .. } => wrapper_path,
        }
    }
}

/// State for non-destructive `Expand` (leaf -> directory replacement).
#[derive(Clone, Debug)]
pub struct ExpandStageState {
    pub stage_path: PathBuf,
    pub final_path: PathBuf,
    pub old_kind: Kind,
    pub desired_mode: u32,
    pub staged: ScopeAccounting,
}

/// Physical scope kind attached to a walker frame.
#[derive(Clone, Debug)]
pub enum ScopeKind {
    /// Paired existing directory (quiescent when `desired_mode` and `desired_xattrs` are `None`!).
    Visible {
        desired_mode: Option<u32>,
        desired_xattrs: Option<Box<DesiredXattrs>>,
    },
    /// Newly created absent directory (`VisibleDirect`).
    VisibleDirect {
        desired_mode: u32,
        needs_deferred_finalize: bool,
        desired_xattrs: Option<Box<DesiredXattrs>>,
    },
    /// Lazy conditional ancestor (`CreateIfNeeded` or `CreateRouteIfNeeded`).
    LazyConditional {
        lazy: Arc<Mutex<LazyAncestor>>,
        desired_mode: Option<u32>,
    },
    /// Non-destructive leaf -> directory expansion stage.
    ExpandStage(Box<ExpandStageState>),
    /// Target-only directory being removed bottom-up.
    RemoveDir,
    /// Optional private-staged root (extension hook for Slice 4 Tier 1 / Tier 2).
    PrivateStage(Box<PrivateStageState>),
}

/// Compact inert opening intent stored on unentered pending child edges.
///
/// Holds ZERO physical directories, stages, permission leases, or `StreamScope`s until
/// `Walker` actually enters the child directory, keeping active stages strictly `O(depth)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildOpenIntent {
    /// Existing paired directory (`KeepDir`).
    Visible {
        desired_mode: Option<u32>,
        desired_xattrs: Option<Box<DesiredXattrs>>,
    },
    /// Absent source-only directory to create on entry (`CreateDir`).
    CreateDir {
        create_mode: CreateMode,
        desired_mode: u32,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        /// Observed `.diff-dirs-stage-*` sibling names in the parent directory (None in the common case).
        avoid_stage_names: Option<Arc<[OsString]>>,
    },
    /// Lazy conditional ancestor to open on entry (`CreateIfNeeded` or `CreateRouteIfNeeded`).
    CreateIfNeeded {
        desired_mode: Option<u32>,
        desired_xattrs: Option<Box<DesiredXattrs>>,
    },
    /// Non-destructive leaf -> directory replacement (`Expand`), opening an `ExpandStage` on entry.
    Expand {
        desired_mode: u32,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        old_kind: Kind,
    },
    /// Target-only directory to remove bottom-up (`RemoveDir`).
    RemoveDir,
}

impl ChildOpenIntent {
    /// Returns `true` if entering this pending child will materialize a pinned scope
    /// (`CreateDir`, `CreateIfNeeded`, `Expand`, `RemoveDir`, or `Visible` with a pending
    /// `desired_mode` / `desired_xattrs`) that cannot pause inside without draining.
    pub fn opens_pinned_scope(&self) -> bool {
        !matches!(
            self,
            Self::Visible {
                desired_mode: None,
                desired_xattrs: None,
            }
        )
    }
}

/// Cached write-access lease state for a [`StreamScope`]'s physical directory.
///
/// Remembers BOTH already-writable checks (`Writable`, which does NOT pin checkpoints)
/// and temporarily relaxed read-only directories (`Relaxed(original)`, which pins until
/// restored on `Step::Finish` / `Step::Cleanup`), eliminating redundant per-leaf `statx` calls.
#[derive(Clone, Debug)]
enum WriteAccess {
    Unchecked,
    Writable,
    Relaxed(Permissions),
}

impl WriteAccess {
    fn relaxed_clone(&self) -> Option<Permissions> {
        match self {
            Self::Relaxed(orig) => Some(orig.clone()),
            Self::Unchecked | Self::Writable => None,
        }
    }

    fn take_relaxed(&mut self) -> Option<Permissions> {
        if matches!(self, Self::Relaxed(_)) {
            match std::mem::replace(self, Self::Unchecked) {
                Self::Relaxed(orig) => Some(orig),
                _ => unreachable!(),
            }
        } else {
            None
        }
    }
}

/// Reusable scratch path storage for sequential leaf operations inside [`SyncStream`].
///
/// Owned by [`SyncStream`] rather than per-directory [`StreamScope`] frames so clean
/// and sharded walks pay zero per-directory memory and zero heap allocations, while
/// sequential leaf creates, replacements, removals, and collapses reuse `dst` and
/// sibling `stage` buffers across the entire run instead of allocating fresh `String`
/// and `PathBuf` instances per leaf.
#[derive(Debug, Default)]
pub(crate) struct LeafPathScratch {
    dst: PathBuf,
    stage: PathBuf,
    pid: u32,
}

impl LeafPathScratch {
    /// Lazily resolve and cache the current process ID (`0` = uninitialized, zero syscalls
    /// when leaf staging is never entered).
    #[inline]
    fn cached_pid(slot: &mut u32) -> u32 {
        if *slot == 0 {
            *slot = std::process::id();
        }
        *slot
    }

    #[cfg(test)]
    #[inline]
    fn pid(&mut self) -> u32 {
        Self::cached_pid(&mut self.pid)
    }

    /// Populate `buf` with `parent.join(name)` while reusing existing capacity.
    #[inline]
    fn write_child(buf: &mut PathBuf, parent: &Path, name: &OsStr) {
        buf.clear();
        let needed = parent.as_os_str().len() + 1 + name.len();
        buf.reserve(needed);
        buf.push(parent);
        buf.push(name);
    }

    #[inline]
    fn set_dst(&mut self, parent: &Path, name: &OsStr) -> &Path {
        Self::write_child(&mut self.dst, parent, name);
        &self.dst
    }
}

/// Format `{prefix}{pid}-{seq}` into a stack buffer (avoiding heap `String`
/// allocation for ordinary short prefixes) and write `parent.join(name)` into
/// `buf`, reusing `buf`'s capacity across replacements and `EEXIST` retries.
fn write_stage_leaf_path(buf: &mut PathBuf, parent: &Path, prefix: &str, pid: u32, seq: u64) {
    use std::io::Write;
    let mut stack_name = [0u8; 96];
    let mut cursor = &mut stack_name[..];
    if write!(cursor, "{prefix}{pid}-{seq}").is_ok() {
        let remaining = cursor.len();
        let written = stack_name.len() - remaining;
        if let Ok(name) = std::str::from_utf8(&stack_name[..written]) {
            LeafPathScratch::write_child(buf, parent, OsStr::new(name));
            return;
        }
    }
    let fallback = format!("{prefix}{pid}-{seq}");
    LeafPathScratch::write_child(buf, parent, OsStr::new(&fallback));
}

/// Prepared observation metadata borrowed from the live `EntryView` for an
/// immediate leaf action, avoiding redundant `symlink_metadata` lookups under
/// the caller-owned stable-tree contract while retaining `donor_abs` fallback
/// when an observation policy omitted donor or target attribute acquisition.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ObservedLeafMeta<'a> {
    pub(crate) donor_abs: Option<&'a Path>,
    pub(crate) donor_meta: Option<&'a Metadata>,
    pub(crate) target_meta: Option<&'a Metadata>,
}

/// Compact 1-byte per-frame observation-summary tracking shared by both read-only and
/// writer lanes so `topmost_divergent` and `changed_dirs` fold identically across lane modes.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObsTrack(u8);

impl ObsTrack {
    const BOTH_SIDES: u8 = 1 << 0;
    const DIRECT_ANCESTOR: u8 = 1 << 1;
    const DIRECT_CHANGED: u8 = 1 << 2;
    const SUBTREE_CHANGED: u8 = 1 << 3;

    #[inline]
    pub const fn new() -> Self {
        Self(0)
    }

    #[inline]
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits & 0x0f)
    }

    #[inline]
    pub const fn to_bits(self) -> u8 {
        self.0
    }

    #[inline]
    pub const fn child_of(parent: Self) -> Self {
        if (parent.0 & (Self::DIRECT_ANCESTOR | Self::DIRECT_CHANGED)) != 0 {
            Self(Self::DIRECT_ANCESTOR)
        } else {
            Self(0)
        }
    }

    #[inline]
    pub fn mark_group(&mut self, changed: bool) -> bool {
        self.0 |= Self::BOTH_SIDES;
        if changed {
            self.0 |= Self::DIRECT_CHANGED | Self::SUBTREE_CHANGED;
            (self.0 & Self::DIRECT_ANCESTOR) == 0
        } else {
            false
        }
    }

    #[inline]
    pub const fn both_sides(self) -> bool {
        (self.0 & Self::BOTH_SIDES) != 0
    }

    #[inline]
    pub const fn subtree_changed(self) -> bool {
        (self.0 & Self::SUBTREE_CHANGED) != 0
    }

    #[inline]
    pub fn mark_subtree_changed(&mut self) {
        self.0 |= Self::SUBTREE_CHANGED;
    }
}

/// Streaming writer scope owned directly inside `Walker`'s `S` frame state.
#[derive(Debug)]
pub struct StreamScope {
    pub relative: PathBuf,
    pub physical_path: PathBuf,
    pub final_path: PathBuf,
    pub kind: ScopeKind,
    pub inside_private: bool,
    pub target_route: Option<Arc<AdmittedRoute>>,
    /// Cached write-access lease for `physical_path` (only `Relaxed` pins & restores).
    write_access: WriteAccess,
    /// Shared lazy write-access lease allocated ONLY when this scope opens a `CreateIfNeeded`
    /// child while still `WriteAccess::Unchecked` (zero overhead on ordinary scopes).
    lazy_write_lease: Option<Arc<Mutex<SharedWriteLease>>>,
    /// Per-run cached Linux process umask (from `/proc/self/status`) to avoid post-mkdir `lstat`.
    cached_umask: Option<u32>,
    pub accounting: ScopeAccounting,
    pub options: ScopeOptions,
    pub finalized: bool,
    pub cleaned_up: bool,
    retained_descendant: bool,
    materialized_lazy_self: bool,
    obs_track: ObsTrack,
    phases: ScopePhases,
}

impl Drop for StreamScope {
    fn drop(&mut self) {
        if self.finalized || self.cleaned_up || self.physical_path.as_os_str().is_empty() {
            return;
        }
        self.sync_lazy_write_lease();
        // Best-effort abandonment backstop: restore relaxed permissions or remove unpublished
        // stages if a stepped writer is dropped early without running to completion or calling
        // `abort_and_drain()`. Structured exits set `finalized`/`cleaned_up` first so this
        // never runs on normal paths or alters structured cleanup error reporting.
        match &mut self.kind {
            ScopeKind::ExpandStage(stage) => {
                if stage.stage_path.exists() {
                    let _ = make_tree_writable_and_remove(&stage.stage_path);
                }
            }
            ScopeKind::PrivateStage(stage) => {
                if stage.published {
                    if let PrivateStageLayout::Wrapper { wrapper_path, .. } = &stage.layout
                        && wrapper_path.exists()
                    {
                        let _ = fs::remove_dir(wrapper_path);
                    }
                } else {
                    let root = stage.cleanup_root();
                    if root.exists() {
                        let _ = make_tree_writable_and_remove(root);
                    }
                }
            }
            ScopeKind::VisibleDirect {
                desired_mode,
                needs_deferred_finalize,
                ..
            } => {
                if !self.inside_private && *needs_deferred_finalize && self.physical_path.exists() {
                    let _ = set_unix_mode(
                        &self.physical_path,
                        *desired_mode,
                        &self.relative,
                        self.phases.as_phases(),
                    );
                }
            }
            ScopeKind::LazyConditional { lazy, desired_mode } => {
                if !self.inside_private
                    && let Some(mode) = *desired_mode
                {
                    let (materialized, needs_finalize) = lazy
                        .lock()
                        .map(|g| (g.materialized, g.needs_deferred_finalize))
                        .unwrap_or((false, false));
                    if materialized && needs_finalize && self.physical_path.exists() {
                        let _ = set_unix_mode(
                            &self.physical_path,
                            mode,
                            &self.relative,
                            self.phases.as_phases(),
                        );
                    }
                }
            }
            ScopeKind::Visible { .. } | ScopeKind::RemoveDir => {
                if let Some(orig) = self.write_access.take_relaxed()
                    && self.physical_path.exists()
                {
                    let _ = fs::set_permissions(&self.physical_path, orig);
                }
            }
        }
    }
}

/// Polymorphic per-lane frame state allowing mixed read-only and writer lanes in ONE `Walker`.
#[derive(Debug)]
pub enum LaneFrame {
    ReadOnly(ObsTrack),
    /// Inert opening intent on an unentered pending child edge (0 disk I/O until entry).
    PendingWriter(ChildOpenIntent),
    /// Materialized active writer scope on an entered frame.
    Writer(Box<StreamScope>),
}

impl LaneFrame {
    pub const fn read_only() -> Self {
        Self::ReadOnly(ObsTrack::new())
    }

    pub(crate) const fn read_only_with_obs(obs: ObsTrack) -> Self {
        Self::ReadOnly(obs)
    }

    pub fn writer(scope: StreamScope) -> Self {
        Self::Writer(Box::new(scope))
    }

    pub fn pending_writer(intent: ChildOpenIntent) -> Self {
        Self::PendingWriter(intent)
    }

    pub fn as_writer(&self) -> Option<&StreamScope> {
        match self {
            Self::Writer(s) => Some(s),
            Self::ReadOnly(_) | Self::PendingWriter(_) => None,
        }
    }

    pub fn as_writer_mut(&mut self) -> Option<&mut StreamScope> {
        match self {
            Self::Writer(s) => Some(s),
            Self::ReadOnly(_) | Self::PendingWriter(_) => None,
        }
    }

    pub fn as_pending_intent(&self) -> Option<&ChildOpenIntent> {
        match self {
            Self::PendingWriter(intent) => Some(intent),
            Self::ReadOnly(_) | Self::Writer(_) => None,
        }
    }

    pub fn is_writer(&self) -> bool {
        matches!(self, Self::Writer(_) | Self::PendingWriter(_))
    }

    #[inline]
    pub(crate) fn obs_track(&self) -> ObsTrack {
        match self {
            Self::ReadOnly(obs) => *obs,
            Self::Writer(scope) => scope.obs_track,
            Self::PendingWriter(_) => ObsTrack::new(),
        }
    }

    #[inline]
    pub(crate) fn obs_track_mut(&mut self) -> Option<&mut ObsTrack> {
        match self {
            Self::ReadOnly(obs) => Some(obs),
            Self::Writer(scope) => Some(&mut scope.obs_track),
            Self::PendingWriter(_) => None,
        }
    }

    /// Returns `true` if this frame represents a pinned (non-quiescent) active scope that
    /// cannot cross a `PartsV7` checkpoint boundary without draining first.
    ///
    /// Inert unentered `PendingWriter` edges hold zero disk resources and are NOT pinned;
    /// their [`ChildOpenIntent`] is serialized directly into `PartsV7`.
    pub fn is_pinned(&self) -> bool {
        match self {
            Self::ReadOnly(_) | Self::PendingWriter(_) => false,
            Self::Writer(scope) => scope.is_pinned(),
        }
    }

    /// Returns `true` when this frame is inside an unpublished `ExpandStage`, `PrivateStage`,
    /// or nested `inside_private` descendant where caller pruning must be refused.
    pub fn is_unpublished_private(&self) -> bool {
        match self {
            Self::ReadOnly(_) | Self::PendingWriter(_) => false,
            Self::Writer(scope) => scope.is_unpublished_private(),
        }
    }
}

impl StreamScope {
    /// Root scope for a paired/existing target root directory.
    pub fn visible_root(target_root: PathBuf, options: ScopeOptions) -> Self {
        Self::visible_root_with_umask(target_root, options, read_process_umask())
    }

    pub(crate) fn visible_root_with_umask(
        target_root: PathBuf,
        options: ScopeOptions,
        cached_umask: Option<u32>,
    ) -> Self {
        Self::visible_root_with_umask_and_xattrs(target_root, None, options, cached_umask)
    }

    pub(crate) fn visible_root_with_umask_and_xattrs(
        target_root: PathBuf,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        options: ScopeOptions,
        cached_umask: Option<u32>,
    ) -> Self {
        Self {
            relative: PathBuf::new(),
            physical_path: target_root.clone(),
            final_path: target_root,
            kind: ScopeKind::Visible {
                desired_mode: None,
                desired_xattrs,
            },
            inside_private: false,
            target_route: None,
            write_access: WriteAccess::Unchecked,
            lazy_write_lease: None,
            cached_umask,
            accounting: ScopeAccounting::default(),
            options,
            finalized: false,
            cleaned_up: false,
            retained_descendant: false,
            materialized_lazy_self: false,
            obs_track: ObsTrack::new(),
            phases: ScopePhases::default(),
        }
    }

    #[cfg(feature = "phase-diagnostics")]
    pub(crate) fn with_phases(
        mut self,
        phases: Option<diff_dirs_measure_phases::PhaseContext>,
    ) -> Self {
        self.phases = ScopePhases { inner: phases };
        self
    }

    /// Zero-syscall placeholder used during temporary `std::mem::replace` borrows.
    pub(crate) fn empty_placeholder() -> Self {
        let mut s = Self::visible_root_with_umask(PathBuf::new(), ScopeOptions::default(), None);
        s.cleaned_up = true;
        s
    }

    /// Root scope for an absent target root that will be created directly (`VisibleDirect`).
    pub fn absent_root(target_root: PathBuf, desired_mode: u32, options: ScopeOptions) -> Self {
        Self::absent_root_with_umask(target_root, desired_mode, options, read_process_umask())
    }

    pub(crate) fn absent_root_with_umask(
        target_root: PathBuf,
        desired_mode: u32,
        options: ScopeOptions,
        cached_umask: Option<u32>,
    ) -> Self {
        Self::absent_root_with_umask_and_xattrs(
            target_root,
            desired_mode,
            None,
            options,
            cached_umask,
        )
    }

    pub(crate) fn absent_root_with_umask_and_xattrs(
        target_root: PathBuf,
        desired_mode: u32,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        options: ScopeOptions,
        cached_umask: Option<u32>,
    ) -> Self {
        Self {
            relative: PathBuf::new(),
            physical_path: target_root.clone(),
            final_path: target_root,
            kind: ScopeKind::VisibleDirect {
                desired_mode,
                needs_deferred_finalize: needs_deferred_dir_mode(desired_mode),
                desired_xattrs,
            },
            inside_private: false,
            target_route: None,
            write_access: WriteAccess::Unchecked,
            lazy_write_lease: None,
            cached_umask,
            accounting: ScopeAccounting::default(),
            options,
            finalized: false,
            cleaned_up: false,
            retained_descendant: false,
            materialized_lazy_self: false,
            obs_track: ObsTrack::new(),
            phases: ScopePhases::default(),
        }
    }

    /// Reconstruct a clean paired visible scope for `QuiescentSync::resume(PartsV7)`.
    pub fn visible_at(relative: PathBuf, target_abs: PathBuf, options: ScopeOptions) -> Self {
        Self::visible_at_with_umask(relative, target_abs, options, read_process_umask())
    }

    pub(crate) fn visible_at_with_umask(
        relative: PathBuf,
        target_abs: PathBuf,
        options: ScopeOptions,
        cached_umask: Option<u32>,
    ) -> Self {
        Self {
            relative,
            physical_path: target_abs.clone(),
            final_path: target_abs,
            kind: ScopeKind::Visible {
                desired_mode: None,
                desired_xattrs: None,
            },
            inside_private: false,
            target_route: None,
            write_access: WriteAccess::Unchecked,
            lazy_write_lease: None,
            cached_umask,
            accounting: ScopeAccounting::default(),
            options,
            finalized: false,
            cleaned_up: false,
            retained_descendant: false,
            materialized_lazy_self: false,
            obs_track: ObsTrack::new(),
            phases: ScopePhases::default(),
        }
    }

    /// Record a sealed selection receipt (`planned`, `deviated`, `retained`, `excluded`)
    /// directly onto this scope BEFORE filesystem writes execute.
    #[inline]
    pub(crate) fn record_selection_receipt(&mut self, receipt: SelectionReceipt) {
        self.accounting.planned += receipt.planned;
        self.accounting.policy.deviated += receipt.deviated;
        self.accounting.policy.retained += receipt.retained;
        self.accounting.policy.excluded += receipt.excluded;
    }

    /// Fold sealed pairwise sharing observations onto this scope BEFORE leaf actions execute.
    #[inline]
    pub(crate) fn record_sharing_accounting(&mut self, sharing: Option<Box<SharingAccounting>>) {
        if let Some(other) = sharing {
            self.accounting.sharing_mut().merge_from(&other);
        }
    }

    #[inline]
    pub(crate) fn did_materialize_lazy_self(&self) -> bool {
        self.materialized_lazy_self
    }

    /// Returns `true` if this open `LazyConditional` scope has already materialized its
    /// directory on disk via a descendant write, without consuming its uncredited receipt.
    pub(crate) fn has_uncredited_lazy_materialization(&self) -> bool {
        if let ScopeKind::LazyConditional { lazy, .. } = &self.kind {
            let (_, materialized, _) = LazyAncestor::peek_uncredited_receipt(lazy);
            materialized
        } else {
            false
        }
    }

    #[inline]
    pub(crate) fn obs_track_mut(&mut self) -> &mut ObsTrack {
        &mut self.obs_track
    }

    #[inline]
    #[cfg(feature = "experimental-continuation")]
    pub(crate) fn set_obs_track(&mut self, obs: ObsTrack) {
        self.obs_track = obs;
    }

    #[inline]
    pub(crate) fn obs_both_sides(&self) -> bool {
        self.obs_track.both_sides()
    }

    #[inline]
    pub(crate) fn obs_subtree_changed(&self) -> bool {
        self.obs_track.subtree_changed()
    }

    #[inline]
    pub(crate) fn mark_obs_subtree_changed(&mut self) {
        self.obs_track.mark_subtree_changed();
    }

    /// Attach the live active-ancestry `AdmittedRoute` for this frame on `Step::Group`.
    pub fn attach_target_route(&mut self, route: Option<Arc<AdmittedRoute>>) {
        if route.is_some() {
            self.target_route = route;
        }
    }

    /// Record an immediate child mutation on this scope's active-ancestry route.
    pub fn note_child_mutation(&self) {
        if let Some(route) = &self.target_route {
            route.note_child_mutation();
        }
    }

    /// Returns `true` if this scope is inside a pinned region (`ExpandStage`, `LazyConditional`,
    /// `RemoveDir`, `PrivateStage`, unfinalized `VisibleDirect` `CreateDir`, or a `Visible`
    /// paired directory with temporarily relaxed permissions or a pending `desired_mode`).
    ///
    /// Note: `WriteAccess::Writable` (confirmed already-writable without chmod) does NOT pin!
    pub fn is_pinned(&self) -> bool {
        let lease_relaxed = self
            .lazy_write_lease
            .as_ref()
            .and_then(|l| l.lock().ok())
            .is_some_and(|g| matches!(g.access, WriteAccess::Relaxed(_)));
        matches!(self.write_access, WriteAccess::Relaxed(_))
            || lease_relaxed
            || !matches!(
                self.kind,
                ScopeKind::Visible {
                    desired_mode: None,
                    desired_xattrs: None,
                }
            )
    }

    /// Returns `true` when this scope is inside an unpublished `ExpandStage`, `PrivateStage`,
    /// or nested `inside_private` descendant where caller pruning would risk publishing an
    /// incomplete replacement or stage.
    pub fn is_unpublished_private(&self) -> bool {
        match &self.kind {
            ScopeKind::ExpandStage(_) => true,
            ScopeKind::PrivateStage(stage) => !stage.published,
            _ => self.inside_private,
        }
    }

    /// Synchronize any lazy parent write-access relaxation performed by a descendant
    /// `LazyAncestor` onto this owning scope so permission restoration and chmod credit
    /// are owned once here.
    fn sync_lazy_write_lease(&mut self) {
        let Some(lease) = &self.lazy_write_lease else {
            return;
        };
        let Ok(mut guard) = lease.lock() else {
            return;
        };
        if guard.relax_chmod_pending_credit {
            guard.relax_chmod_pending_credit = false;
            self.accounting.progress.directory_permissions_set += 1;
        }
        match (&self.write_access, &guard.access) {
            (WriteAccess::Unchecked, WriteAccess::Writable) => {
                self.write_access = WriteAccess::Writable;
            }
            (WriteAccess::Unchecked, WriteAccess::Relaxed(_)) => {
                if let Some(orig) = guard.access.take_relaxed() {
                    guard.access = WriteAccess::Writable;
                    self.write_access = WriteAccess::Relaxed(orig);
                }
            }
            _ => {}
        }
    }

    /// Pending lazy-relax chmod count not yet synchronized onto `self.accounting` (for
    /// non-consuming mid-stream snapshots).
    fn pending_lazy_relax_chmods(&self) -> u64 {
        self.lazy_write_lease
            .as_ref()
            .and_then(|l| l.lock().ok())
            .map_or(0, |g| u64::from(g.relax_chmod_pending_credit))
    }

    /// Fold this open scope's accounting into a non-consuming point-in-time snapshot
    /// (`SyncStream::report_snapshot` / `QuiescentSync::snapshot_quiescent`).
    ///
    /// Visible scopes fold their full visible progress and completed counts; unpublished
    /// private/expand stages and nested `inside_private` frames fold only provisional/local
    /// disposition counters so `visible_completed` and visible `progress` remain strictly
    /// truthful until publication succeeds.
    pub(crate) fn fold_into_snapshot_accounting(&self, dst: &mut ScopeAccounting) {
        let published_private =
            matches!(&self.kind, ScopeKind::PrivateStage(stage) if stage.published);
        if self.inside_private && !published_private {
            dst.local_completed += self.accounting.local_completed;
            dst.provisional_completed += self.accounting.provisional_completed;
            dst.unpublished_aborted += self.accounting.unpublished_aborted;
            dst.published_roots += self.accounting.published_roots;
            dst.lazy_ancestors_materialized += self.accounting.lazy_ancestors_materialized;
            dst.planned += self.accounting.planned;
            dst.policy += self.accounting.policy.clone();
            dst.staging_slots_created += self.accounting.staging_slots_created;
        } else {
            dst.merge_from(&self.accounting);
            dst.progress.directory_permissions_set += self.pending_lazy_relax_chmods();
        }
        match &self.kind {
            ScopeKind::ExpandStage(stage) => {
                dst.local_completed += stage.staged.local_completed;
                dst.provisional_completed += stage.staged.provisional_completed;
                dst.unpublished_aborted += stage.staged.unpublished_aborted;
                dst.planned += stage.staged.planned;
                dst.policy += stage.staged.policy.clone();
                dst.staging_slots_created += stage.staged.staging_slots_created;
                dst.lazy_ancestors_materialized += stage.staged.lazy_ancestors_materialized;
            }
            ScopeKind::PrivateStage(stage) if !stage.published => {
                dst.local_completed += stage.staged.local_completed;
                dst.provisional_completed += stage.staged.provisional_completed;
                dst.unpublished_aborted += stage.staged.unpublished_aborted;
                dst.planned += stage.staged.planned;
                dst.policy += stage.staged.policy.clone();
                dst.staging_slots_created += stage.staged.staging_slots_created;
                dst.lazy_ancestors_materialized += stage.staged.lazy_ancestors_materialized;
            }
            ScopeKind::LazyConditional { lazy, .. } => {
                let (attempted, materialized, used_chmod) =
                    LazyAncestor::peek_uncredited_receipt(lazy);
                if attempted {
                    dst.planned += 1;
                }
                if materialized {
                    dst.lazy_ancestors_materialized += 1;
                    if self.inside_private {
                        dst.local_completed += 1;
                        dst.provisional_completed += 1;
                    } else {
                        dst.progress.directories_created += 1;
                        dst.progress.directory_permissions_set += u64::from(used_chmod);
                        dst.local_completed += 1;
                        dst.visible_completed += 1;
                    }
                }
            }
            _ => {}
        }
    }

    /// Materialize the root directory if this scope started as an absent root and hasn't been created yet.
    pub fn ensure_root_exists(&mut self) -> Result<(), EffectError> {
        let absent_root_params =
            if self.relative.as_os_str().is_empty() && !self.physical_path.exists() {
                match &mut self.kind {
                    ScopeKind::VisibleDirect {
                        desired_mode,
                        desired_xattrs,
                        ..
                    } => Some((*desired_mode, desired_xattrs.take())),
                    _ => None,
                }
            } else {
                None
            };
        if let Some((desired_mode, desired_xattrs)) = absent_root_params {
            let policy = self.options.publication;
            if policy != PublicationPolicy::VisibleDirect {
                let parent_dir = self.final_path.parent().ok_or_else(|| {
                    EffectError::refused(
                        "open_private_stage",
                        &self.relative,
                        "absent root has no parent directory for private staging",
                    )
                })?;
                match evaluate_private_placement(parent_dir, desired_mode, &self.relative)? {
                    PrivatePlacementDecision::Tier1Sibling => {
                        let stage_path = create_exclusive_stage_dir(
                            parent_dir,
                            ".diff-dirs-stage-",
                            &self.relative,
                            self.final_path.file_name(),
                            &[],
                            self.cached_umask,
                            self.phases.as_phases(),
                        )?;
                        if let Some(desired) = desired_xattrs.as_deref()
                            && let Err(err) = apply_xattrs_with_policy(
                                &stage_path,
                                &self.relative,
                                &desired.xattrs,
                                desired.policy,
                                false,
                            )
                        {
                            let _ = self
                                .phases
                                .as_phases()
                                .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                                    fs::remove_dir(&stage_path)
                                });
                            return Err(err);
                        }
                        self.accounting.planned += 1;
                        self.accounting.staging_slots_created += 1;
                        let mut staged = ScopeAccounting::default();
                        staged.progress.directories_created = 1;
                        staged.local_completed = 1;
                        staged.provisional_completed = 1;
                        let needs_deferred_finalize = (desired_mode & 0o7777) != 0o700;
                        self.physical_path = stage_path.clone();
                        self.kind = ScopeKind::PrivateStage(Box::new(PrivateStageState {
                            layout: PrivateStageLayout::Sibling { stage_path },
                            final_path: self.final_path.clone(),
                            desired_mode,
                            needs_deferred_finalize,
                            published: false,
                            staged,
                        }));
                        self.inside_private = true;
                        self.write_access = WriteAccess::Writable;
                        return Ok(());
                    }
                    PrivatePlacementDecision::Tier2Wrapper => {
                        let wrapper_path = create_exclusive_stage_dir(
                            parent_dir,
                            ".diff-dirs-stage-",
                            &self.relative,
                            self.final_path.file_name(),
                            &[],
                            self.cached_umask,
                            self.phases.as_phases(),
                        )?;
                        let root_path = wrapper_path.join("root");
                        let (used_chmod, needs_deferred_finalize) = match create_dir_direct(
                            &root_path,
                            desired_mode,
                            self.cached_umask,
                            self.phases.as_phases(),
                        ) {
                            Ok(res) => res,
                            Err(err) => {
                                let _ = self
                                    .phases
                                    .as_phases()
                                    .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                                        fs::remove_dir(&wrapper_path)
                                    });
                                return Err(err);
                            }
                        };
                        if let Some(desired) = desired_xattrs.as_deref()
                            && let Err(err) = apply_xattrs_with_policy(
                                &root_path,
                                &self.relative,
                                &desired.xattrs,
                                desired.policy,
                                false,
                            )
                        {
                            let _ = self
                                .phases
                                .as_phases()
                                .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                                    fs::remove_dir(&root_path)
                                });
                            let _ = self
                                .phases
                                .as_phases()
                                .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                                    fs::remove_dir(&wrapper_path)
                                });
                            return Err(err);
                        }
                        self.accounting.planned += 1;
                        self.accounting.staging_slots_created += 1;
                        let mut staged = ScopeAccounting::default();
                        staged.progress.directories_created = 1;
                        staged.progress.directory_permissions_set = u64::from(used_chmod);
                        staged.local_completed = 1;
                        staged.provisional_completed = 1;
                        self.physical_path = root_path.clone();
                        self.kind = ScopeKind::PrivateStage(Box::new(PrivateStageState {
                            layout: PrivateStageLayout::Wrapper {
                                wrapper_path,
                                root_path,
                            },
                            final_path: self.final_path.clone(),
                            desired_mode,
                            needs_deferred_finalize,
                            published: false,
                            staged,
                        }));
                        self.inside_private = true;
                        self.write_access = WriteAccess::Writable;
                        return Ok(());
                    }
                    PrivatePlacementDecision::Ineligible {
                        reason,
                        unsupported,
                    } => match policy {
                        PublicationPolicy::RequirePrivate => {
                            return Err(if unsupported {
                                EffectError::unsupported(
                                    "open_private_stage",
                                    &self.relative,
                                    reason,
                                )
                            } else {
                                EffectError::refused("open_private_stage", &self.relative, reason)
                            });
                        }
                        PublicationPolicy::PreferPrivate => {
                            // Pre-start fallback to fast `VisibleDirect`.
                        }
                        PublicationPolicy::VisibleDirect => unreachable!(),
                    },
                }
            }

            self.accounting.planned += 1;
            let (used_chmod, deferred) = create_dir_direct(
                &self.physical_path,
                desired_mode,
                self.cached_umask,
                self.phases.as_phases(),
            )?;
            if let Some(desired) = desired_xattrs.as_deref() {
                apply_xattrs_with_policy(
                    &self.physical_path,
                    &self.relative,
                    &desired.xattrs,
                    desired.policy,
                    false,
                )?;
            }
            if let ScopeKind::VisibleDirect {
                needs_deferred_finalize,
                ..
            } = &mut self.kind
            {
                *needs_deferred_finalize = deferred;
            }
            self.write_access = WriteAccess::Writable;
            self.accounting.progress.directories_created += 1;
            self.accounting.progress.directory_permissions_set += u64::from(used_chmod);
            self.accounting.local_completed += 1;
            self.accounting.visible_completed += 1;
        }
        Ok(())
    }

    /// Ensure any parent-linked `LazyConditional` ancestor chain is materialized before a child write.
    ///
    /// Materialization credit is intentionally claimed **once** on each owning
    /// `ScopeKind::LazyConditional` coordinate on `Step::Finish` / `Step::Cleanup`
    /// rather than charged to whichever descendant triggered it first.
    pub fn ensure_materialized(&mut self) -> Result<(), EffectError> {
        self.ensure_root_exists()?;
        if let ScopeKind::LazyConditional { lazy, .. } = &self.kind {
            let _ = LazyAncestor::ensure_materialized_with_phases(lazy, self.phases.as_phases())?;
            self.write_access = WriteAccess::Writable;
        }
        Ok(())
    }

    /// Claim and credit this scope's own `LazyConditional` materialization receipt once on
    /// its owning ancestor coordinate (`Step::Finish` or `Step::Cleanup`).
    fn credit_lazy_self(&mut self) {
        let ScopeKind::LazyConditional { lazy, .. } = &self.kind else {
            return;
        };
        let (attempted, materialized, used_chmod) = LazyAncestor::take_receipt(lazy);
        if attempted {
            self.accounting.planned += 1;
        }
        if materialized {
            self.materialized_lazy_self = true;
            self.accounting.lazy_ancestors_materialized += 1;
            let delta = Progress {
                directories_created: 1,
                directory_permissions_set: u64::from(used_chmod),
                ..Progress::default()
            };
            self.record_mutation(delta, 1, 0);
        }
    }

    /// Ensure this target directory is owner-writable before mutating children.
    ///
    /// Caches BOTH `WriteAccess::Writable` (already writable, zero pinning) and
    /// `WriteAccess::Relaxed(orig)` (temporarily relaxed, restored on Finish/Cleanup),
    /// so freshly created directories issue 0 `statx` calls and existing directories
    /// issue at most 1 `statx` across all children!
    pub fn ensure_writable(&mut self) -> Result<(), EffectError> {
        self.ensure_materialized()?;
        self.sync_lazy_write_lease();
        match self.write_access {
            WriteAccess::Writable | WriteAccess::Relaxed(_) => return Ok(()),
            WriteAccess::Unchecked => {}
        }
        let meta = self
            .phases
            .as_phases()
            .operation(kernel::effect::OBSERVE_METADATA, || {
                fs::symlink_metadata(&self.physical_path)
            })
            .map_err(|e| EffectError::from_io("stat_dir", &self.relative, &e))?;
        let orig = meta.permissions();
        let writable = platform::writable(orig.clone(), true);
        if !platform::same_permissions(&orig, &writable) {
            self.phases
                .as_phases()
                .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                    fs::set_permissions(&self.physical_path, writable)
                })
                .map_err(|e| EffectError::from_io("relax_dir", &self.relative, &e))?;
            self.accounting.progress.directory_permissions_set += 1;
            self.write_access = WriteAccess::Relaxed(orig);
        } else {
            self.write_access = WriteAccess::Writable;
        }
        if let Some(lease) = &self.lazy_write_lease
            && let Ok(mut guard) = lease.lock()
        {
            guard.access = WriteAccess::Writable;
        }
        Ok(())
    }

    /// Credit a leaf or directory mutation into either this scope's visible accounting or the
    /// nearest unpublished provisional owner (`ExpandStage` / `PrivateStage` / `inside_private`),
    /// transferring provisional credit to `visible_completed` once at publication.
    fn record_mutation(&mut self, delta: Progress, op_count: usize, renewed: usize) {
        match &mut self.kind {
            ScopeKind::ExpandStage(stage) => {
                stage.staged.progress += delta;
                stage.staged.local_completed += op_count;
                stage.staged.provisional_completed += op_count;
                stage.staged.renewed_owned += renewed;
            }
            ScopeKind::PrivateStage(stage) => {
                stage.staged.progress += delta;
                stage.staged.local_completed += op_count;
                stage.staged.provisional_completed += op_count;
                stage.staged.renewed_owned += renewed;
            }
            _ if self.inside_private => {
                self.accounting.progress += delta;
                self.accounting.local_completed += op_count;
                self.accounting.provisional_completed += op_count;
                self.accounting.renewed_owned += renewed;
            }
            _ => {
                self.accounting.progress += delta;
                self.accounting.local_completed += op_count;
                self.accounting.visible_completed += op_count;
                self.accounting.renewed_owned += renewed;
            }
        }
    }

    /// Fold a completed child scope's accounting into this parent scope on postorder `Step::Finish`.
    pub fn absorb_child_finish(&mut self, child_accounting: &ScopeAccounting) {
        match &mut self.kind {
            ScopeKind::ExpandStage(stage) => {
                stage.staged.merge_from(child_accounting);
            }
            ScopeKind::PrivateStage(stage) => {
                stage.staged.merge_from(child_accounting);
            }
            _ => {
                self.accounting.merge_from(child_accounting);
            }
        }
    }

    /// Fold a failed/unwound child scope's disposition receipt into this parent scope on `Step::Cleanup`.
    fn absorb_child_cleanup(&mut self, child_accounting: &ScopeAccounting, child_visible: bool) {
        if child_visible {
            self.accounting.merge_from(child_accounting);
        } else {
            match &mut self.kind {
                ScopeKind::ExpandStage(stage) => {
                    stage.staged.merge_aborted_disposition(child_accounting);
                }
                ScopeKind::PrivateStage(stage) => {
                    stage.staged.merge_aborted_disposition(child_accounting);
                }
                _ => {
                    self.accounting.merge_aborted_disposition(child_accounting);
                }
            }
        }
    }

    /// Materialize a child `StreamScope` lazily from its inert [`ChildOpenIntent`] when
    /// `Walker` actually enters that child directory.
    pub fn open_child_from_intent(
        &mut self,
        name: &OsStr,
        rel: PathBuf,
        intent: ChildOpenIntent,
    ) -> Result<Self, EffectError> {
        match intent {
            ChildOpenIntent::Visible {
                desired_mode,
                desired_xattrs,
            } => Ok(self.open_paired_child_with_xattrs(name, rel, desired_mode, desired_xattrs)),
            ChildOpenIntent::CreateDir {
                create_mode,
                desired_mode,
                desired_xattrs,
                avoid_stage_names,
            } => self.open_created_child_with_avoid(
                name,
                rel,
                create_mode,
                desired_mode,
                desired_xattrs,
                avoid_stage_names.as_deref().unwrap_or(&[]),
            ),
            ChildOpenIntent::CreateIfNeeded {
                desired_mode,
                desired_xattrs,
            } => Ok(self.open_conditional_child_with_xattrs(
                name,
                rel,
                desired_mode,
                desired_xattrs,
            )),
            ChildOpenIntent::Expand {
                desired_mode,
                desired_xattrs,
                old_kind,
            } => self.open_expand_child_with_xattrs(
                name,
                rel,
                desired_mode,
                desired_xattrs,
                old_kind,
            ),
            ChildOpenIntent::RemoveDir => Ok(self.open_remove_dir_child(name, rel)),
        }
    }

    /// Open a paired existing child directory scope (`KeepDir`).
    pub fn open_paired_child(&self, name: &OsStr, rel: PathBuf, desired_mode: Option<u32>) -> Self {
        self.open_paired_child_with_xattrs(name, rel, desired_mode, None)
    }

    fn open_paired_child_with_xattrs(
        &self,
        name: &OsStr,
        rel: PathBuf,
        desired_mode: Option<u32>,
        desired_xattrs: Option<Box<DesiredXattrs>>,
    ) -> Self {
        Self {
            relative: rel,
            physical_path: self.physical_path.join(name),
            final_path: self.final_path.join(name),
            kind: ScopeKind::Visible {
                desired_mode,
                desired_xattrs,
            },
            inside_private: self.inside_private,
            target_route: None,
            write_access: WriteAccess::Unchecked,
            lazy_write_lease: None,
            cached_umask: self.cached_umask,
            accounting: ScopeAccounting::default(),
            options: self.options.clone(),
            finalized: false,
            cleaned_up: false,
            retained_descendant: false,
            materialized_lazy_self: false,
            obs_track: ObsTrack::child_of(self.obs_track),
            phases: self.phases.clone(),
        }
    }

    /// Open a newly created child directory scope (`CreateDir`: `VisibleDirect` or two-tier
    /// `PrivateStage` according to `CreateMode` / `ScopeOptions::publication`).
    pub fn open_created_child(
        &mut self,
        name: &OsStr,
        rel: PathBuf,
        mode: CreateMode,
        desired_mode: u32,
    ) -> Result<Self, EffectError> {
        self.open_created_child_with_avoid(name, rel, mode, desired_mode, None, &[])
    }

    fn open_created_child_with_avoid(
        &mut self,
        name: &OsStr,
        rel: PathBuf,
        mode: CreateMode,
        desired_mode: u32,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        avoid_stage_names: &[OsString],
    ) -> Result<Self, EffectError> {
        self.options.faults.check_write(&rel)?;
        let effective_policy = effective_publication_policy(mode, self.options.publication);
        let final_path = self.final_path.join(name);

        if !self.inside_private && effective_policy != PublicationPolicy::VisibleDirect {
            // Decide Tier 1 / Tier 2 / Ineligible BEFORE relaxing parent or creating any stage!
            self.ensure_materialized()?;
            match evaluate_private_placement(&self.physical_path, desired_mode, &rel)? {
                PrivatePlacementDecision::Tier1Sibling => {
                    self.ensure_writable()?;
                    let stage_path = create_exclusive_stage_dir(
                        &self.physical_path,
                        ".diff-dirs-stage-",
                        &rel,
                        Some(name),
                        avoid_stage_names,
                        self.cached_umask,
                        self.phases.as_phases(),
                    )?;
                    if let Some(desired) = desired_xattrs.as_deref()
                        && let Err(err) = apply_xattrs_with_policy(
                            &stage_path,
                            &rel,
                            &desired.xattrs,
                            desired.policy,
                            false,
                        )
                    {
                        let _ = self
                            .phases
                            .as_phases()
                            .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                                fs::remove_dir(&stage_path)
                            });
                        return Err(err);
                    }
                    self.note_child_mutation();
                    self.accounting.staging_slots_created += 1;
                    let mut staged = ScopeAccounting::default();
                    staged.progress.directories_created = 1;
                    staged.local_completed = 1;
                    staged.provisional_completed = 1;
                    let needs_deferred_finalize = (desired_mode & 0o7777) != 0o700;
                    return Ok(Self {
                        relative: rel,
                        physical_path: stage_path.clone(),
                        final_path: final_path.clone(),
                        kind: ScopeKind::PrivateStage(Box::new(PrivateStageState {
                            layout: PrivateStageLayout::Sibling { stage_path },
                            final_path,
                            desired_mode,
                            needs_deferred_finalize,
                            published: false,
                            staged,
                        })),
                        inside_private: true,
                        target_route: None,
                        write_access: WriteAccess::Writable,
                        lazy_write_lease: None,
                        cached_umask: self.cached_umask,
                        accounting: ScopeAccounting::default(),
                        options: self.options.clone(),
                        finalized: false,
                        cleaned_up: false,
                        retained_descendant: false,
                        materialized_lazy_self: false,
                        obs_track: ObsTrack::new(),
                        phases: self.phases.clone(),
                    });
                }
                PrivatePlacementDecision::Tier2Wrapper => {
                    self.ensure_writable()?;
                    let wrapper_path = create_exclusive_stage_dir(
                        &self.physical_path,
                        ".diff-dirs-stage-",
                        &rel,
                        Some(name),
                        avoid_stage_names,
                        self.cached_umask,
                        self.phases.as_phases(),
                    )?;
                    let root_path = wrapper_path.join("root");
                    let (used_chmod, needs_deferred_finalize) = match create_dir_direct(
                        &root_path,
                        desired_mode,
                        self.cached_umask,
                        self.phases.as_phases(),
                    ) {
                        Ok(res) => res,
                        Err(err) => {
                            let _ = self
                                .phases
                                .as_phases()
                                .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                                    fs::remove_dir(&wrapper_path)
                                });
                            return Err(err);
                        }
                    };
                    if let Some(desired) = desired_xattrs.as_deref()
                        && let Err(err) = apply_xattrs_with_policy(
                            &root_path,
                            &rel,
                            &desired.xattrs,
                            desired.policy,
                            false,
                        )
                    {
                        let _ = self
                            .phases
                            .as_phases()
                            .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                                fs::remove_dir(&root_path)
                            });
                        let _ = self
                            .phases
                            .as_phases()
                            .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                                fs::remove_dir(&wrapper_path)
                            });
                        return Err(err);
                    }
                    self.note_child_mutation();
                    self.accounting.staging_slots_created += 1;
                    let mut staged = ScopeAccounting::default();
                    staged.progress.directories_created = 1;
                    staged.progress.directory_permissions_set = u64::from(used_chmod);
                    staged.local_completed = 1;
                    staged.provisional_completed = 1;
                    return Ok(Self {
                        relative: rel,
                        physical_path: root_path.clone(),
                        final_path: final_path.clone(),
                        kind: ScopeKind::PrivateStage(Box::new(PrivateStageState {
                            layout: PrivateStageLayout::Wrapper {
                                wrapper_path,
                                root_path,
                            },
                            final_path,
                            desired_mode,
                            needs_deferred_finalize,
                            published: false,
                            staged,
                        })),
                        inside_private: true,
                        target_route: None,
                        write_access: WriteAccess::Writable,
                        lazy_write_lease: None,
                        cached_umask: self.cached_umask,
                        accounting: ScopeAccounting::default(),
                        options: self.options.clone(),
                        finalized: false,
                        cleaned_up: false,
                        retained_descendant: false,
                        materialized_lazy_self: false,
                        obs_track: ObsTrack::new(),
                        phases: self.phases.clone(),
                    });
                }
                PrivatePlacementDecision::Ineligible {
                    reason,
                    unsupported,
                } => match effective_policy {
                    PublicationPolicy::RequirePrivate => {
                        return Err(if unsupported {
                            EffectError::unsupported("open_private_stage", rel, reason)
                        } else {
                            EffectError::refused("open_private_stage", rel, reason)
                        });
                    }
                    PublicationPolicy::PreferPrivate => {
                        // Pre-start fallback to fast `VisibleDirect` (never `chmod` parent,
                        // never fall back to slow per-file staging!).
                    }
                    PublicationPolicy::VisibleDirect => unreachable!(),
                },
            }
        }

        self.ensure_writable()?;
        let physical_path = self.physical_path.join(name);
        let (used_chmod, needs_deferred_finalize) = create_dir_direct(
            &physical_path,
            desired_mode,
            self.cached_umask,
            self.phases.as_phases(),
        )?;
        if let Some(desired) = desired_xattrs.as_deref()
            && let Err(err) = apply_xattrs_with_policy(
                &physical_path,
                &rel,
                &desired.xattrs,
                desired.policy,
                false,
            )
        {
            let _ = self
                .phases
                .as_phases()
                .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                    fs::remove_dir(&physical_path)
                });
            return Err(err);
        }
        self.note_child_mutation();
        let delta = Progress {
            directories_created: 1,
            directory_permissions_set: u64::from(used_chmod),
            ..Progress::default()
        };
        self.record_mutation(delta, 1, 0);
        Ok(Self {
            relative: rel,
            physical_path,
            final_path,
            kind: ScopeKind::VisibleDirect {
                desired_mode,
                needs_deferred_finalize,
                desired_xattrs: None,
            },
            inside_private: self.inside_private,
            target_route: None,
            write_access: WriteAccess::Writable,
            lazy_write_lease: None,
            cached_umask: self.cached_umask,
            accounting: ScopeAccounting::default(),
            options: self.options.clone(),
            finalized: false,
            cleaned_up: false,
            retained_descendant: false,
            materialized_lazy_self: false,
            obs_track: ObsTrack::new(),
            phases: self.phases.clone(),
        })
    }

    /// Open a lazy `CreateIfNeeded` / `CreateRouteIfNeeded` child scope without touching the filesystem yet.
    pub fn open_conditional_child(
        &mut self,
        name: &OsStr,
        rel: PathBuf,
        desired_mode: Option<u32>,
    ) -> Self {
        self.open_conditional_child_with_xattrs(name, rel, desired_mode, None)
    }

    fn open_conditional_child_with_xattrs(
        &mut self,
        name: &OsStr,
        rel: PathBuf,
        desired_mode: Option<u32>,
        desired_xattrs: Option<Box<DesiredXattrs>>,
    ) -> Self {
        let physical_path = self.physical_path.join(name);
        let final_path = self.final_path.join(name);
        let (parent_lazy, parent_lease) = match &self.kind {
            ScopeKind::LazyConditional { lazy, .. } => (Some(Arc::clone(lazy)), None),
            _ => {
                let lease = if matches!(self.write_access, WriteAccess::Unchecked) {
                    Some(Arc::clone(self.lazy_write_lease.get_or_insert_with(|| {
                        Arc::new(Mutex::new(SharedWriteLease {
                            physical_path: self.physical_path.clone(),
                            relative: self.relative.clone(),
                            access: WriteAccess::Unchecked,
                            relax_chmod_pending_credit: false,
                        }))
                    })))
                } else {
                    None
                };
                (None, lease)
            }
        };
        let lazy = LazyAncestor::new_with_umask(
            parent_lazy,
            parent_lease,
            self.target_route.clone(),
            physical_path.clone(),
            desired_mode,
            desired_xattrs,
            self.inside_private,
            self.cached_umask,
        );
        Self {
            relative: rel,
            physical_path,
            final_path,
            kind: ScopeKind::LazyConditional { lazy, desired_mode },
            inside_private: self.inside_private,
            target_route: None,
            write_access: WriteAccess::Unchecked,
            lazy_write_lease: None,
            cached_umask: self.cached_umask,
            accounting: ScopeAccounting::default(),
            options: self.options.clone(),
            finalized: false,
            cleaned_up: false,
            retained_descendant: false,
            materialized_lazy_self: false,
            obs_track: ObsTrack::new(),
            phases: self.phases.clone(),
        }
    }

    /// Open an `ExpandStage` private directory for non-destructive leaf -> directory replacement.
    pub fn open_expand_child(
        &mut self,
        name: &OsStr,
        rel: PathBuf,
        desired_mode: u32,
        old_kind: Kind,
    ) -> Result<Self, EffectError> {
        self.open_expand_child_with_xattrs(name, rel, desired_mode, None, old_kind)
    }

    fn open_expand_child_with_xattrs(
        &mut self,
        name: &OsStr,
        rel: PathBuf,
        desired_mode: u32,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        old_kind: Kind,
    ) -> Result<Self, EffectError> {
        self.options.faults.check_write(&rel)?;
        self.ensure_writable()?;

        let final_path = self.final_path.join(name);
        let stage_path = create_exclusive_stage_dir(
            &self.physical_path,
            ".diff-dirs-expand-",
            &rel,
            Some(name),
            &[],
            self.cached_umask,
            self.phases.as_phases(),
        )?;
        if let Some(desired) = desired_xattrs.as_deref()
            && let Err(mut err) =
                apply_xattrs_with_policy(&stage_path, &rel, &desired.xattrs, desired.policy, false)
        {
            if let Err(rm_err) = self
                .phases
                .as_phases()
                .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                    fs::remove_dir(&stage_path)
                })
                && rm_err.kind() != io::ErrorKind::NotFound
            {
                err.push_secondary(EffectError::from_io("cleanup_stage_dir", &rel, &rm_err));
            }
            return Err(err);
        }
        self.note_child_mutation();
        self.accounting.staging_slots_created += 1;

        Ok(Self {
            relative: rel,
            physical_path: stage_path.clone(),
            final_path: final_path.clone(),
            kind: ScopeKind::ExpandStage(Box::new(ExpandStageState {
                stage_path,
                final_path,
                old_kind,
                desired_mode,
                staged: ScopeAccounting::default(),
            })),
            inside_private: true,
            target_route: None,
            write_access: WriteAccess::Writable,
            lazy_write_lease: None,
            cached_umask: self.cached_umask,
            accounting: ScopeAccounting::default(),
            options: self.options.clone(),
            finalized: false,
            cleaned_up: false,
            retained_descendant: false,
            materialized_lazy_self: false,
            obs_track: ObsTrack::new(),
            phases: self.phases.clone(),
        })
    }

    /// Open a target-only `RemoveDir` child scope for bottom-up removal.
    pub fn open_remove_dir_child(&self, name: &OsStr, rel: PathBuf) -> Self {
        Self {
            relative: rel,
            physical_path: self.physical_path.join(name),
            final_path: self.final_path.join(name),
            kind: ScopeKind::RemoveDir,
            inside_private: self.inside_private,
            target_route: None,
            write_access: WriteAccess::Unchecked,
            lazy_write_lease: None,
            cached_umask: self.cached_umask,
            accounting: ScopeAccounting::default(),
            options: self.options.clone(),
            finalized: false,
            cleaned_up: false,
            retained_descendant: false,
            materialized_lazy_self: false,
            obs_track: ObsTrack::new(),
            phases: self.phases.clone(),
        }
    }

    /// Returns `true` if sibling `CreateLeaf` operations in this scope target disjoint
    /// newly created paths inside an absent or private subtree (`VisibleDirect`, `PrivateStage`,
    /// or any scope with `inside_private == true`), making concurrent `O_CREAT | O_EXCL` leaf
    /// creation safe with zero staging-arena or route-invalidation contention.
    #[cfg(feature = "parallel")]
    pub(crate) fn allows_parallel_create_leaves(&self) -> bool {
        self.inside_private
            || matches!(
                self.kind,
                ScopeKind::VisibleDirect { .. } | ScopeKind::PrivateStage(_)
            )
    }

    /// Execute a batch of disjoint sibling `CreateLeaf` operations concurrently on `pool`
    /// using a soft `AtomicBool` stop flag (do not start newly queued leaves after an error;
    /// join all already-started workers cleanly; pick deterministic first error by native slot
    /// index; aggregate exact `ScopeAccounting` counts).
    #[cfg(feature = "parallel")]
    pub(crate) fn apply_parallel_create_leaves(
        &mut self,
        pool: &rayon::ThreadPool,
        items: &[(&OsStr, &Path, &LeafPayload)],
    ) -> Result<(), EffectError> {
        use rayon::prelude::*;
        use std::sync::atomic::{AtomicBool, Ordering};

        if items.is_empty() {
            return Ok(());
        }
        // Ensure parent dir is writable ONCE on the calling thread before spawning workers
        // (zero mutex/stat contention inside workers!).
        self.ensure_writable()?;

        let physical_dir = &self.physical_path;
        let options = &self.options;
        #[cfg(feature = "phase-diagnostics")]
        let scope_phases = &self.phases;
        let stop = AtomicBool::new(false);

        let outcomes: Vec<Option<Result<Progress, EffectError>>> = pool.install(|| {
            items
                .par_iter()
                .map(|(name, rel, payload)| {
                    if stop.load(Ordering::Relaxed) {
                        return None;
                    }
                    if let Err(err) = options.faults.check_write(rel) {
                        stop.store(true, Ordering::Relaxed);
                        return Some(Err(err));
                    }
                    let dst = physical_dir.join(name);
                    #[cfg(feature = "phase-diagnostics")]
                    let worker_ctx = scope_phases.worker_context();
                    #[cfg(feature = "phase-diagnostics")]
                    let phases = kernel::Phases::new(worker_ctx.as_ref());
                    #[cfg(not(feature = "phase-diagnostics"))]
                    let phases = kernel::Phases::NONE;
                    match install_leaf_direct(&dst, rel, payload, options, phases) {
                        Ok(progress) => Some(Ok(progress)),
                        Err(err) => {
                            stop.store(true, Ordering::Relaxed);
                            Some(Err(err))
                        }
                    }
                })
                .collect()
        });

        let mut first_error: Option<EffectError> = None;
        let mut total_progress = Progress::default();
        let mut succeeded = 0usize;
        for outcome in outcomes {
            match outcome {
                Some(Ok(progress)) => {
                    total_progress += progress;
                    succeeded += 1;
                }
                Some(Err(err)) => {
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
                None => {}
            }
        }

        if succeeded > 0 {
            self.note_child_mutation();
            self.record_mutation(total_progress, succeeded, 0);
        }

        if let Some(err) = first_error {
            Err(err)
        } else {
            Ok(())
        }
    }

    /// Execute one sealed bound leaf action (including bounded `Collapse`) immediately inside
    /// this scope, borrowing `name` and `rel` directly from the live `ObservedLane` slot and
    /// reusing `scratch` path buffers across leaves.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_bound_leaf_action<P, E>(
        &mut self,
        lane_id: usize,
        donor_slot_idx: usize,
        name: &OsStr,
        rel: &Path,
        observed: ObservedLeafMeta<'_>,
        action: &BoundAction<P::Context>,
        obs_policy: &P,
        eff_policy: &E,
        route_validation: RouteValidation,
        resources: &ObservationResources,
        donor_sharing: &mut DonorSharingCache,
        scratch: &mut LeafPathScratch,
    ) -> Result<(), EffectError>
    where
        P: ObservationPolicy,
        E: EffectPolicy<P::Context>,
    {
        match action {
            BoundAction::TraverseDir { .. }
            | BoundAction::KeepDir { .. }
            | BoundAction::CreateDir { .. }
            | BoundAction::CreateRouteIfNeeded { .. }
            | BoundAction::CreateIfNeeded { .. }
            | BoundAction::RemoveDir { .. }
            | BoundAction::Expand { .. } => Ok(()),

            BoundAction::CreateLeaf { payload } => {
                self.options.faults.check_write(rel)?;
                self.ensure_writable()?;
                let dst = scratch.set_dst(&self.physical_path, name);
                let progress =
                    install_leaf_direct(dst, rel, payload, &self.options, self.phases.as_phases())?;
                self.note_child_mutation();
                self.record_mutation(progress, 1, 0);
                Ok(())
            }

            BoundAction::ReplaceLeaf {
                mode,
                payload,
                old_kind,
            } => {
                self.options.faults.check_write(rel)?;
                self.ensure_writable()?;
                LeafPathScratch::write_child(&mut scratch.dst, &self.physical_path, name);
                let progress = self.install_replacement_leaf(
                    &scratch.dst,
                    rel,
                    *mode,
                    payload,
                    *old_kind,
                    &mut scratch.stage,
                    &mut scratch.pid,
                )?;
                self.note_child_mutation();
                self.record_mutation(progress, 1, 0);
                Ok(())
            }

            BoundAction::RenewOwned {
                mode,
                payload,
                old_kind,
                sharing_plan,
                ..
            } => {
                if let Some(plan) = sharing_plan {
                    let s = self.accounting.sharing_mut();
                    if plan.privacy_repair {
                        s.privacy_renewals_attempted += 1;
                    }
                    if plan.sharing_repair {
                        s.sharing_renewals_attempted += 1;
                    }
                }
                self.options.faults.check_write(rel)?;
                self.ensure_writable()?;
                LeafPathScratch::write_child(&mut scratch.dst, &self.physical_path, name);

                // Strict staged verification: probe `(donor, staged_path)` BEFORE `rename`
                // publication so an unmet verification obligation cleans up the stage and
                // preserves the old `dst` inode/bytes untouched (`PreRetirement`, 0 installs).
                if *mode == ReplaceMode::AtomicStagedReplace
                    && let Some(plan) = sharing_plan.filter(|p| p.verify_after_install)
                    && let LeafPayload::File { source_abs, .. } = payload
                {
                    let progress = install_staged_sibling_leaf_into(
                        &self.physical_path,
                        ".diff-dirs-leaf-",
                        rel,
                        payload,
                        &self.options,
                        self.phases.as_phases(),
                        &mut scratch.stage,
                        &mut scratch.pid,
                    )?;
                    self.accounting.staging_slots_created += 1;
                    let stage_slot = scratch.stage.as_path();

                    let verified_sharing = match verify_repaired_pair(
                        donor_slot_idx,
                        source_abs,
                        stage_slot,
                        rel,
                        plan,
                        donor_sharing,
                        resources,
                        &mut self.accounting,
                    ) {
                        Ok(v) => v,
                        Err(mut err) => {
                            if let Err(rm_err) = remove_target_leaf(
                                stage_slot,
                                payload_kind(payload),
                                payload_metadata(payload),
                                self.phases.as_phases(),
                            ) && rm_err.kind() != io::ErrorKind::NotFound
                            {
                                err.push_secondary(EffectError::from_io(
                                    "cleanup_staged_leaf",
                                    rel,
                                    &rm_err,
                                ));
                            }
                            return Err(err);
                        }
                    };

                    if let Err(e) = self
                        .phases
                        .as_phases()
                        .operation(kernel::effect::EFFECT_PUBLISH, || {
                            fs::rename(stage_slot, &scratch.dst)
                        })
                    {
                        let mut err = EffectError::from_io("replace_rename", rel, &e);
                        if let Err(rm_err) = remove_target_leaf(
                            stage_slot,
                            payload_kind(payload),
                            payload_metadata(payload),
                            self.phases.as_phases(),
                        ) && rm_err.kind() != io::ErrorKind::NotFound
                        {
                            err.push_secondary(EffectError::from_io(
                                "cleanup_staged_leaf",
                                rel,
                                &rm_err,
                            ));
                        }
                        return Err(err);
                    }

                    self.note_child_mutation();
                    self.record_mutation(progress, 1, 1);
                    let s = self.accounting.sharing_mut();
                    if plan.privacy_repair {
                        s.privacy_renewals_installed += 1;
                    }
                    if plan.sharing_repair {
                        s.sharing_renewals_installed += 1;
                    }
                    if verified_sharing {
                        s.sharing_repairs_verified += 1;
                    }
                    return Ok(());
                }

                let progress = self.install_replacement_leaf(
                    &scratch.dst,
                    rel,
                    *mode,
                    payload,
                    *old_kind,
                    &mut scratch.stage,
                    &mut scratch.pid,
                )?;
                self.note_child_mutation();
                self.record_mutation(progress, 1, 1);
                if let Some(plan) = sharing_plan {
                    {
                        let s = self.accounting.sharing_mut();
                        if plan.privacy_repair {
                            s.privacy_renewals_installed += 1;
                        }
                        if plan.sharing_repair {
                            s.sharing_renewals_installed += 1;
                        }
                    }
                    if plan.verify_after_install
                        && let LeafPayload::File { source_abs, .. } = payload
                    {
                        match verify_repaired_pair(
                            donor_slot_idx,
                            source_abs,
                            &scratch.dst,
                            rel,
                            *plan,
                            donor_sharing,
                            resources,
                            &mut self.accounting,
                        ) {
                            Ok(verified_sharing) => {
                                if verified_sharing {
                                    self.accounting.sharing_mut().sharing_repairs_verified += 1;
                                }
                            }
                            Err(err) => {
                                return Err(err.with_disposition(
                                    FailureDisposition::InstalledVerificationUnmet,
                                ));
                            }
                        }
                    }
                }
                Ok(())
            }

            BoundAction::ConformMetadata {
                executable,
                target_metadata,
            } => {
                self.options.faults.check_write(rel)?;
                let dst = scratch.set_dst(&self.physical_path, name);
                let changed = kernel::conform_retained_executable(
                    dst,
                    target_metadata,
                    observed.donor_meta,
                    observed.donor_abs,
                    *executable,
                    self.phases.as_phases(),
                )
                .map_err(|err| match err {
                    kernel::ConformExecutableError::Refused(reason) => {
                        EffectError::refused("conform_metadata", rel, reason)
                    }
                    kernel::ConformExecutableError::Io(e) => {
                        EffectError::from_io("conform_metadata", rel, &e)
                    }
                    kernel::ConformExecutableError::Unsupported(reason) => {
                        EffectError::unsupported("conform_metadata", rel, reason)
                    }
                })?;
                if changed {
                    self.accounting.retained_permissions_set += 1;
                }
                Ok(())
            }

            BoundAction::ConformXattrs {
                policy, desired, ..
            } => {
                self.options.faults.check_write(rel)?;
                let dst = scratch.set_dst(&self.physical_path, name);
                let (changed, post_err) =
                    apply_xattrs_in_place(dst, observed, rel, desired, *policy)?;
                if changed {
                    self.accounting.xattrs_conformed += 1;
                }
                if let Some(err) = post_err {
                    return Err(err);
                }
                Ok(())
            }

            BoundAction::RemoveLeaf { old_kind } => {
                self.options.faults.check_write(rel)?;
                self.ensure_writable()?;
                let dst = scratch.set_dst(&self.physical_path, name);
                remove_target_leaf(dst, *old_kind, None, self.phases.as_phases())
                    .map_err(|e| EffectError::from_io("remove_leaf", rel, &e))?;
                self.note_child_mutation();
                let progress = if *old_kind == Kind::Symlink {
                    Progress {
                        symlinks_removed: 1,
                        ..Progress::default()
                    }
                } else {
                    Progress {
                        files_removed: 1,
                        ..Progress::default()
                    }
                };
                self.record_mutation(progress, 1, 0);
                Ok(())
            }

            BoundAction::Collapse {
                payload,
                child_context,
            } => {
                self.options.faults.check_write(rel)?;
                LeafPathScratch::write_child(&mut scratch.dst, &self.physical_path, name);
                let target_dir = scratch.dst.as_path();

                // Phase 1: Bounded READ-ONLY preflight pass on the exact same `Walker`!
                // Refuses cleanly BEFORE touching parent permissions, staging, or deleting ANY descendant.
                collapse_preflight_on_walker(
                    obs_policy,
                    eff_policy,
                    lane_id,
                    rel,
                    target_dir,
                    child_context.clone(),
                    route_validation,
                )?;

                // Phase 2: Prepare the incoming leaf in an exclusive sibling staging slot
                // outside the doomed subtree BEFORE deleting anything inside `target_dir`.
                // Any donor-open, clone, copy, xattr, or postcheck failure leaves `target_dir`
                // and all descendants untouched with `PreRetirement` and zero stage residue
                // (and any parent permission relaxation is restored on `Step::Cleanup`).
                self.ensure_writable()?;
                let installed = install_staged_sibling_leaf_into(
                    &self.physical_path,
                    ".diff-dirs-leaf-",
                    rel,
                    payload,
                    &self.options,
                    self.phases.as_phases(),
                    &mut scratch.stage,
                    &mut scratch.pid,
                )?;
                let stage_slot = scratch.stage.as_path();
                self.note_child_mutation();
                self.accounting.staging_slots_created += 1;

                // Phase 3: Remove the doomed target subtree bottom-up on `Walker`, crediting
                // interior removals incrementally as they succeed and restoring relaxed modes
                // on surviving directories if any removal fails. The unpublished staged sibling
                // is NEVER credited as visible until Phase 4 publishes it, and is cleaned up on
                // any removal failure.
                let mut acc = CollapseRemoveAcc::default();
                let remove_res = collapse_remove_on_walker(
                    rel,
                    target_dir,
                    route_validation,
                    &self.options.faults,
                    #[cfg(feature = "phase-diagnostics")]
                    self.phases.inner.clone(),
                    &mut acc,
                );
                self.accounting.planned += acc.planned;
                if acc.mutated {
                    self.note_child_mutation();
                }
                if acc.visible_count > 0 || acc.progress != Progress::default() {
                    self.record_mutation(acc.progress, acc.visible_count, 0);
                }
                if let Err(mut err) = remove_res {
                    if let Err(rm_err) = remove_target_leaf(
                        stage_slot,
                        payload_kind(payload),
                        payload_metadata(payload),
                        self.phases.as_phases(),
                    ) && rm_err.kind() != io::ErrorKind::NotFound
                    {
                        err.push_secondary(EffectError::from_io(
                            "cleanup_staged_leaf",
                            rel,
                            &rm_err,
                        ));
                    }
                    return Err(err);
                }

                // Phase 4: Publish the prepared sibling stage into `target_dir` (preferring
                // kernel `atomic_noreplace_rename` so a concurrent collider is never clobbered).
                // Credit the leaf installation ONLY after publication succeeds.
                let publish_res = self
                    .options
                    .faults
                    .check_publish(rel)
                    .and_then(|()| {
                        publish_staged_collapse_leaf(
                            stage_slot,
                            target_dir,
                            rel,
                            self.phases.as_phases(),
                        )
                    })
                    .map_err(|e| e.with_disposition(FailureDisposition::RetiredUnfilled));
                if let Err(mut err) = publish_res {
                    if let Err(rm_err) = remove_target_leaf(
                        stage_slot,
                        payload_kind(payload),
                        payload_metadata(payload),
                        self.phases.as_phases(),
                    ) && rm_err.kind() != io::ErrorKind::NotFound
                    {
                        err.push_secondary(EffectError::from_io(
                            "cleanup_staged_leaf",
                            rel,
                            &rm_err,
                        ));
                    }
                    return Err(err);
                }

                self.note_child_mutation();
                self.record_mutation(installed, 1, 0);
                Ok(())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn install_replacement_leaf(
        &mut self,
        dst: &Path,
        rel: &Path,
        mode: ReplaceMode,
        payload: &LeafPayload,
        old_kind: Kind,
        stage_buf: &mut PathBuf,
        cached_pid: &mut u32,
    ) -> Result<Progress, EffectError> {
        match mode {
            ReplaceMode::DirectReplace => match payload {
                // Handle-based regular-file replacement (`Copy` everywhere, plus `ReflinkRequired`
                // and `ReflinkOrCopy` on Linux where `ioctl(FICLONE)` operates directly on open
                // file descriptors): open the donor regular file ONCE *before* retiring `dst`,
                // then pass that single open handle into clone/copy/fallback and drop it
                // immediately when this operation returns.
                //
                // This avoids a second donor open, any permission precheck or extra stat, any
                // speculative batch of open descriptors, and any extra path allocation.
                LeafPayload::File {
                    source_abs,
                    metadata,
                    xattrs,
                } if uses_handle_based_file_install(self.options.copy_policy) => {
                    let phases = self.phases.as_phases();
                    let mut source = phases
                        .operation(kernel::effect::OBSERVE_OPEN_SOURCE, || {
                            File::open(source_abs)
                        })
                        .map_err(|e| EffectError::from_io("open_donor", rel, &e).on_donor())?;
                    remove_target_leaf(dst, old_kind, None, phases)
                        .map_err(|e| EffectError::from_io("replace_unlink", rel, &e))?;
                    install_opened_file_direct(
                        &mut source,
                        dst,
                        rel,
                        metadata,
                        xattrs.as_deref(),
                        self.options.copy_policy,
                        self.options.postcheck,
                        &self.options.faults,
                        phases,
                    )
                    .map_err(|e| e.with_disposition(FailureDisposition::RetiredUnfilled))
                }
                // Separate non-handle paths:
                // - Symlinks (`LeafPayload::Symlink`): never opened; literal `link_target` was
                //   already read during selection enrichment before any write began.
                // - Non-Linux path-only clone (`ReflinkRequired` / `ReflinkOrCopy` via
                //   `reflink_copy`, which accepts paths rather than open descriptors): cannot
                //   reuse an already-open donor handle without adding a second open; callers
                //   needing pre-retirement protection there should select `AtomicStagedReplace`.
                _ => {
                    let phases = self.phases.as_phases();
                    remove_target_leaf(dst, old_kind, None, phases)
                        .map_err(|e| EffectError::from_io("replace_unlink", rel, &e))?;
                    install_leaf_direct(dst, rel, payload, &self.options, phases)
                        .map_err(|e| e.with_disposition(FailureDisposition::RetiredUnfilled))
                }
            },
            ReplaceMode::AtomicStagedReplace => {
                // Opt-in atomic replace: exclusively create a private sibling slot via
                // `O_CREAT | O_EXCL` / `symlink` with `EEXIST` retry (zero TOCTOU stat race!),
                // then atomically rename. Old leaf at `dst` stays untouched if clone/copy fails!
                let progress = install_staged_sibling_leaf_into(
                    &self.physical_path,
                    ".diff-dirs-leaf-",
                    rel,
                    payload,
                    &self.options,
                    self.phases.as_phases(),
                    stage_buf,
                    cached_pid,
                )?;
                self.accounting.staging_slots_created += 1;
                let stage_slot = stage_buf.as_path();
                if let Err(e) = self
                    .phases
                    .as_phases()
                    .operation(kernel::effect::EFFECT_PUBLISH, || {
                        fs::rename(stage_slot, dst)
                    })
                {
                    let mut err = EffectError::from_io("replace_rename", rel, &e);
                    if let Err(rm_err) = remove_target_leaf(
                        stage_slot,
                        payload_kind(payload),
                        payload_metadata(payload),
                        self.phases.as_phases(),
                    ) && rm_err.kind() != io::ErrorKind::NotFound
                    {
                        err.push_secondary(EffectError::from_io(
                            "cleanup_staged_leaf",
                            rel,
                            &rm_err,
                        ));
                    }
                    return Err(err);
                }
                Ok(progress)
            }
        }
    }

    /// Mark that a descendant inside this scope was intentionally retained/pruned so a
    /// `RemoveDir` container is preserved cleanly instead of failing with `ENOTEMPTY`.
    pub fn note_retained_descendant(&mut self) {
        self.retained_descendant = true;
    }

    /// Postorder finalization invoked ONLY on `Step::Finish`.
    ///
    /// Finalizes read-only directory modes (`0550`), publishes `ExpandStage` / `PrivateStage`,
    /// or removes an emptied `RemoveDir`, folding visible progress into `parent`.
    pub fn finalize(&mut self, parent: Option<&mut StreamScope>) -> Result<(), EffectError> {
        self.finalize_with_coverage(parent, true)
    }

    /// Postorder finalization with explicit child coverage knowledge.
    pub fn finalize_with_coverage(
        &mut self,
        parent: Option<&mut StreamScope>,
        complete_coverage: bool,
    ) -> Result<(), EffectError> {
        self.finalize_with_coverage_and_pruning(parent, complete_coverage, 0)
    }

    /// Postorder finalization with explicit child coverage and caller-pruning knowledge.
    ///
    /// - `complete_coverage` tracks whether any descendants were excluded/pruned/unenumerated
    ///   (used to retain non-empty `RemoveDir` containers).
    /// - `caller_pruned_children` tracks explicit mid-stream caller pruning (`prune_top_children`
    ///   / `extra_pruned_children`) separately from policy exclusions (`names()`), refusing
    ///   coupled `ExpandStage` / `PrivateStage` publication when required children were pruned
    ///   without breaking legitimate scoped copies.
    pub fn finalize_with_coverage_and_pruning(
        &mut self,
        mut parent: Option<&mut StreamScope>,
        complete_coverage: bool,
        caller_pruned_children: usize,
    ) -> Result<(), EffectError> {
        self.sync_lazy_write_lease();
        self.options.faults.check_finalize(&self.relative)?;

        // Claim any uncredited `CreateIfNeeded` materialization receipt on its owning
        // ancestor coordinate before finalizing permissions (idempotent if cleanup also runs).
        self.credit_lazy_self();

        // Conform paired `Visible` directory xattrs before restoring relaxed permissions or
        // applying read-only `desired_mode` (0 syscalls when `desired_xattrs` is `None`).
        let visible_xattrs = match &mut self.kind {
            ScopeKind::Visible { desired_xattrs, .. } => desired_xattrs.take(),
            _ => None,
        };
        if let Some(desired) = visible_xattrs {
            self.ensure_writable()?;
            let changed = apply_xattrs_with_policy(
                &self.physical_path,
                &self.relative,
                &desired.xattrs,
                desired.policy,
                true,
            )?;
            if changed {
                self.accounting.xattrs_conformed += 1;
            }
        }

        let phases = self.phases.as_phases();
        match &mut self.kind {
            ScopeKind::Visible { desired_mode, .. } => {
                // Retain `WriteAccess::Relaxed` until restoration actually succeeds so failed
                // restoration still leaves the lease intact for `cleanup_on_failure` / `Drop`.
                if let Some(orig) = self.write_access.relaxed_clone()
                    && self.physical_path.exists()
                {
                    phases
                        .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                            fs::set_permissions(&self.physical_path, orig)
                        })
                        .map_err(|e| {
                            EffectError::from_io("restore_dir_permissions", &self.relative, &e)
                                .with_disposition(FailureDisposition::PublishedCleanupFailed)
                        })?;
                    self.write_access = WriteAccess::Unchecked;
                    self.accounting.progress.directory_permissions_set += 1;
                }
                if let Some(mode) = *desired_mode {
                    set_unix_mode(&self.physical_path, mode, &self.relative, phases).map_err(
                        |e| e.with_disposition(FailureDisposition::PublishedCleanupFailed),
                    )?;
                    self.accounting.progress.directory_permissions_set += 1;
                }
            }
            ScopeKind::VisibleDirect {
                desired_mode,
                needs_deferred_finalize,
                ..
            } => {
                if *needs_deferred_finalize {
                    let res =
                        set_unix_mode(&self.physical_path, *desired_mode, &self.relative, phases);
                    if let Err(err) = res {
                        return Err(if self.inside_private {
                            err
                        } else {
                            err.with_disposition(FailureDisposition::PublishedCleanupFailed)
                        });
                    }
                    self.accounting.progress.directory_permissions_set += 1;
                    *needs_deferred_finalize = false;
                }
            }
            ScopeKind::LazyConditional { lazy, desired_mode } => {
                if let Some(mode) = *desired_mode {
                    let (materialized, needs_finalize) = {
                        let guard = lazy.lock().expect("lazy lock");
                        (guard.materialized, guard.needs_deferred_finalize)
                    };
                    if materialized && needs_finalize {
                        let res = set_unix_mode(&self.physical_path, mode, &self.relative, phases);
                        if let Err(err) = res {
                            return Err(if self.inside_private {
                                err
                            } else {
                                err.with_disposition(FailureDisposition::PublishedCleanupFailed)
                            });
                        }
                        self.accounting.progress.directory_permissions_set += 1;
                    }
                }
            }
            ScopeKind::ExpandStage(stage) => {
                if caller_pruned_children > 0 {
                    return Err(EffectError::refused(
                        "finalize_expand",
                        &self.relative,
                        "refusing to publish incomplete ExpandStage after caller-pruned children",
                    ));
                }
                // 1. Finalize staged root's target permissions (including `0550`!).
                set_unix_mode(
                    &stage.stage_path,
                    stage.desired_mode,
                    &self.relative,
                    phases,
                )?;
                stage.staged.progress.directory_permissions_set += 1;

                // 2. Unlink the old target leaf and rename the finalized stage into place.
                remove_target_leaf(&stage.final_path, stage.old_kind, None, phases).map_err(
                    |e| EffectError::from_io("expand_unlink_old_leaf", &self.relative, &e),
                )?;
                phases
                    .operation(kernel::effect::EFFECT_PUBLISH, || {
                        fs::rename(&stage.stage_path, &stage.final_path)
                    })
                    .map_err(|e| {
                        EffectError::from_io("expand_publish_rename", &self.relative, &e)
                            .with_disposition(FailureDisposition::RetiredUnfilled)
                    })?;

                if let Some(p) = parent.as_deref() {
                    p.note_child_mutation();
                }

                // 3. Credit all staged operations + removed old leaf + created dir to visible progress!
                if stage.old_kind == Kind::Symlink {
                    stage.staged.progress.symlinks_removed += 1;
                } else {
                    stage.staged.progress.files_removed += 1;
                }
                stage.staged.progress.directories_created += 1;
                stage.staged.local_completed += 1;
                stage.staged.provisional_completed += 1;

                let mut published = std::mem::take(&mut stage.staged);
                published.visible_completed += published.provisional_completed;
                published.provisional_completed = 0;
                published.published_roots += 1;
                self.accounting.merge_from(&published);
            }
            ScopeKind::PrivateStage(stage) => {
                if caller_pruned_children > 0 {
                    return Err(EffectError::refused(
                        "finalize_private_stage",
                        &self.relative,
                        "refusing to publish incomplete PrivateStage after caller-pruned children",
                    ));
                }
                // Two-tier private publication (Tier 1 `0700` sibling or Tier 2 `0700` wrapper)
                // using strictly verified `atomic_noreplace_rename` (zero `PublishThenRestrictRoot`,
                // zero `exists()` + overwriting `fs::rename` emulation!).
                let active_dir = stage.active_dir().to_path_buf();
                if stage.needs_deferred_finalize {
                    set_unix_mode(&active_dir, stage.desired_mode, &self.relative, phases)?;
                    stage.staged.progress.directory_permissions_set += 1;
                    stage.needs_deferred_finalize = false;
                }
                match phases.operation(kernel::effect::EFFECT_PUBLISH, || {
                    platform::atomic_noreplace_rename(&active_dir, &stage.final_path)
                }) {
                    Ok(()) => {}
                    Err(platform::AtomicRenameError::AlreadyExists(e)) => {
                        return Err(EffectError::collision(
                            "publish_private_noreplace",
                            &self.relative,
                            e.to_string(),
                        ));
                    }
                    Err(platform::AtomicRenameError::Unsupported(e)) => {
                        return Err(EffectError::unsupported(
                            "publish_private_noreplace",
                            &self.relative,
                            e.to_string(),
                        ));
                    }
                    Err(platform::AtomicRenameError::Io(e)) => {
                        return Err(EffectError::from_io(
                            "publish_private_noreplace",
                            &self.relative,
                            &e,
                        ));
                    }
                }

                // CRITICAL: `atomic_noreplace_rename` succeeded! Provisional credit transfers
                // to visible credit immediately with `published_roots += 1`. If removing the
                // empty Tier 2 wrapper below fails, the root is already published and
                // `visible_completed` + `published_roots` + `progress` MUST remain credited honestly.
                stage.published = true;
                if let Some(p) = parent.as_deref() {
                    p.note_child_mutation();
                }
                let mut published = std::mem::take(&mut stage.staged);
                published.visible_completed += published.provisional_completed;
                published.provisional_completed = 0;
                published.published_roots += 1;
                self.accounting.merge_from(&published);

                if let PrivateStageLayout::Wrapper { wrapper_path, .. } = &stage.layout {
                    self.options
                        .faults
                        .check_wrapper_cleanup(&self.relative)
                        .map_err(|e| {
                            e.with_disposition(FailureDisposition::PublishedCleanupFailed)
                        })?;
                    phases
                        .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                            fs::remove_dir(wrapper_path)
                        })
                        .map_err(|e| {
                            EffectError::from_io("remove_private_wrapper", &self.relative, &e)
                                .with_disposition(FailureDisposition::PublishedCleanupFailed)
                        })?;
                }
            }
            ScopeKind::RemoveDir => {
                let keep_container = !complete_coverage || self.retained_descendant;
                if keep_container {
                    if let Some(orig) = self.write_access.relaxed_clone()
                        && self.physical_path.exists()
                    {
                        phases
                            .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                                fs::set_permissions(&self.physical_path, orig)
                            })
                            .map_err(|e| {
                                EffectError::from_io("restore_dir_permissions", &self.relative, &e)
                                    .with_disposition(FailureDisposition::PublishedCleanupFailed)
                            })?;
                        self.write_access = WriteAccess::Unchecked;
                        self.accounting.progress.directory_permissions_set += 1;
                    }
                    self.accounting.policy.retained += 1;
                    if let Some(p) = parent.as_deref_mut() {
                        p.note_retained_descendant();
                    }
                } else {
                    if let Some(p) = parent.as_deref_mut() {
                        p.ensure_writable()?;
                    }
                    phases
                        .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                            fs::remove_dir(&self.physical_path)
                        })
                        .map_err(|e| EffectError::from_io("remove_dir", &self.relative, &e))?;
                    // Release the permission lease strictly AFTER `rmdir` succeeds so failed
                    // removal retains `WriteAccess::Relaxed` for `cleanup_on_failure` / `Drop`!
                    self.write_access = WriteAccess::Unchecked;
                    if let Some(p) = parent.as_deref() {
                        p.note_child_mutation();
                    }
                    self.accounting.progress.directories_removed += 1;
                    self.accounting.local_completed += 1;
                    self.accounting.visible_completed += 1;
                }
            }
        }

        self.finalized = true;
        if let Some(p) = parent {
            p.absorb_child_finish(&self.accounting);
        }
        Ok(())
    }

    /// Mandatory postorder cleanup invoked ONLY on `Step::Cleanup` when a lane has failed.
    ///
    /// - Restores `0700` on finalized `0550` interiors before removing unpublished `ExpandStage`
    ///   or `PrivateStage` directories.
    /// - Restores deferred target modes on created visible dirs so we don't leave broken modes.
    /// - Preserves secondary cleanup errors instead of swallowing them.
    /// - Folds honest visible completed credit (0 for unpublished private stages) into `parent`.
    pub fn cleanup_on_failure(
        &mut self,
        parent: Option<&mut StreamScope>,
    ) -> Result<(), LaneError> {
        self.cleanup_on_failure_effect(parent)
            .map_err(EffectError::into_lane_error)
    }

    /// Cold-path typed variant of [`Self::cleanup_on_failure`] preserving [`EffectError`]
    /// kind, OS error code, side, and post-publication disposition.
    pub(crate) fn cleanup_on_failure_effect(
        &mut self,
        parent: Option<&mut StreamScope>,
    ) -> Result<(), EffectError> {
        self.cleaned_up = true;
        self.sync_lazy_write_lease();

        // Claim any uncredited `CreateIfNeeded` materialization receipt on its owning
        // ancestor coordinate even when unwinding on failure.
        self.credit_lazy_self();

        let injected = self.options.faults.check_cleanup(&self.relative);

        let mut stage_was_published = false;
        let physical_res: Result<(), EffectError> = match &mut self.kind {
            ScopeKind::ExpandStage(stage) => {
                // Unpublished ExpandStage NEVER credits visible work and NEVER touches old leaf,
                // while truthfully recording locally completed staged work as `unpublished_aborted`.
                let staged = std::mem::take(&mut stage.staged);
                self.accounting.visible_completed = 0;
                self.accounting.renewed_owned = 0;
                self.accounting.progress = Progress::default();
                self.accounting.unpublished_aborted += self.accounting.provisional_completed;
                self.accounting.provisional_completed = 0;
                self.accounting.merge_aborted_disposition(&staged);
                if stage.stage_path.exists() {
                    make_tree_writable_and_remove(&stage.stage_path).map_err(|e| {
                        EffectError::from_io("cleanup_expand_stage", &self.relative, &e)
                    })
                } else {
                    Ok(())
                }
            }
            ScopeKind::PrivateStage(stage) => {
                if stage.published {
                    // Rename already succeeded and transferred `visible_completed` + `published_roots`
                    // credit to `self.accounting`! Never zero credit and never touch `final_path`.
                    stage_was_published = true;
                    if let PrivateStageLayout::Wrapper { wrapper_path, .. } = &stage.layout
                        && wrapper_path.exists()
                    {
                        fs::remove_dir(wrapper_path).map_err(|e| {
                            EffectError::from_io("cleanup_private_wrapper", &self.relative, &e)
                                .with_disposition(FailureDisposition::PublishedCleanupFailed)
                        })
                    } else {
                        Ok(())
                    }
                } else {
                    let staged = std::mem::take(&mut stage.staged);
                    self.accounting.visible_completed = 0;
                    self.accounting.renewed_owned = 0;
                    self.accounting.progress = Progress::default();
                    self.accounting.unpublished_aborted += self.accounting.provisional_completed;
                    self.accounting.provisional_completed = 0;
                    self.accounting.merge_aborted_disposition(&staged);
                    let root = stage.cleanup_root().to_path_buf();
                    if root.exists() {
                        make_tree_writable_and_remove(&root).map_err(|e| {
                            EffectError::from_io("cleanup_private_stage", &self.relative, &e)
                        })
                    } else {
                        Ok(())
                    }
                }
            }
            ScopeKind::VisibleDirect {
                desired_mode,
                needs_deferred_finalize,
                ..
            } => {
                if !self.inside_private && *needs_deferred_finalize && self.physical_path.exists() {
                    set_unix_mode(
                        &self.physical_path,
                        *desired_mode,
                        &self.relative,
                        self.phases.as_phases(),
                    )
                } else {
                    Ok(())
                }
            }
            ScopeKind::LazyConditional { lazy, desired_mode } => {
                if !self.inside_private
                    && let Some(mode) = *desired_mode
                {
                    let (materialized, needs_finalize) = {
                        let g = lazy.lock().expect("lazy lock");
                        (g.materialized, g.needs_deferred_finalize)
                    };
                    if materialized && needs_finalize && self.physical_path.exists() {
                        set_unix_mode(
                            &self.physical_path,
                            mode,
                            &self.relative,
                            self.phases.as_phases(),
                        )
                    } else {
                        Ok(())
                    }
                } else {
                    Ok(())
                }
            }
            ScopeKind::Visible { .. } | ScopeKind::RemoveDir => {
                if let Some(orig) = self.write_access.relaxed_clone()
                    && self.physical_path.exists()
                {
                    self.phases
                        .as_phases()
                        .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                            fs::set_permissions(&self.physical_path, orig)
                        })
                        .map_err(|e| {
                            EffectError::from_io(
                                "cleanup_restore_dir_permissions",
                                &self.relative,
                                &e,
                            )
                        })?;
                    self.write_access = WriteAccess::Unchecked;
                    Ok(())
                } else {
                    Ok(())
                }
            }
        };

        // Fold either visible completed work (including an already-published root whose Tier 2
        // wrapper removal failed) OR non-visible aborted disposition receipts (local_completed,
        // unpublished_aborted, planned, policy) up to the parent frame.
        if !self.inside_private || stage_was_published {
            if let Some(p) = parent {
                p.absorb_child_cleanup(&self.accounting, true);
            }
        } else {
            self.accounting.unpublished_aborted += self.accounting.provisional_completed;
            self.accounting.provisional_completed = 0;
            self.accounting.visible_completed = 0;
            self.accounting.renewed_owned = 0;
            self.accounting.progress = Progress::default();
            if let Some(p) = parent {
                p.absorb_child_cleanup(&self.accounting, false);
            }
        }

        if let Err(err) = injected {
            return Err(if stage_was_published {
                err.with_disposition(FailureDisposition::PublishedCleanupFailed)
            } else {
                err
            });
        }
        physical_res
    }
}

/// Returns `true` if `desired_mode` is not owner-rwx (`0o700`), meaning we must start
/// owner-writable while populating children and finalize the target mode on postorder `Step::Finish`.
pub(crate) fn needs_deferred_dir_mode(desired_mode: u32) -> bool {
    #[cfg(unix)]
    {
        (desired_mode & 0o700) != 0o700
    }
    #[cfg(not(unix))]
    {
        let _ = desired_mode;
        false
    }
}

/// Remove a target leaf safely across platforms:
/// - On Unix: delegates directly to `platform::remove_leaf` with ZERO extra syscalls.
/// - On Windows: ensures `Kind::Symlink` always has `Metadata` (querying `symlink_metadata`
///   when `None`) so `platform::remove_leaf` never panics distinguishing `symlink_dir` vs `symlink_file`.
fn remove_target_leaf(
    path: &Path,
    kind: Kind,
    metadata: Option<&Metadata>,
    phases: kernel::Phases<'_>,
) -> io::Result<()> {
    #[cfg(windows)]
    {
        if kind == Kind::Symlink && metadata.is_none() {
            let fetched = phases.operation(kernel::effect::OBSERVE_METADATA, || {
                fs::symlink_metadata(path)
            })?;
            return phases.operation(kernel::effect::EFFECT_REMOVE_LEAF, || {
                platform::remove_leaf(path, kind, Some(&fetched))
            });
        }
    }
    phases.operation(kernel::effect::EFFECT_REMOVE_LEAF, || {
        platform::remove_leaf(path, kind, metadata)
    })
}

/// Read the active process umask once per run on Linux from `/proc/self/status`.
///
/// Intentionally NOT cached in a process-global `OnceLock` so in-process callers/tests
/// that change `umask` between runs remain 100% accurate.
#[cfg(target_os = "linux")]
pub(crate) fn read_process_umask() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    parse_proc_status_umask(&status)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn read_process_umask() -> Option<u32> {
    None
}

#[cfg(any(target_os = "linux", test))]
fn parse_proc_status_umask(status: &str) -> Option<u32> {
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Umask:") {
            return u32::from_str_radix(rest.trim(), 8).ok().map(|m| m & 0o7777);
        }
    }
    None
}

/// Create a directory directly according to the `VisibleDirect` contract:
/// - Normal owner-writable dirs (`desired_mode & 0o700 == 0o700`): created directly with
///   `DirBuilder::mode(desired_mode)` — ZERO unnecessary `0700` `chmod` churn! When
///   `cached_umask` is available on Linux, checks `(create_mode & (umask | 0o7000)) != 0`
///   with ZERO post-`mkdir` `lstat`; only issues `chmod` when umask masked bits away (or
///   special bits were requested). Falls back to `symlink_metadata` only when `cached_umask`
///   is `None`.
/// - Genuinely read-only donor dirs (e.g. `0o550`): created owner-writable (`0o700`) and
///   marked `needs_deferred_finalize = true` for postorder `Step::Finish`.
///
/// Returns `(did_chmod, needs_deferred_finalize)`.
///
/// TODO(bucket-c): Under a `2755` (setgid) parent on Unix, `mkdir(2)` inherits the setgid bit
/// even when `desired_mode` is `0755`, and the zero-`lstat` umask shortcut below skips `chmod`
/// when `(expected_now & (umask | 0o7000)) == 0`. Documented mode contract: we intentionally
/// avoid an unconditional post-`mkdir` `lstat` on the fast path; if strict setgid stripping is
/// required in the future, propagate a parent-has-setgid bit from parent metadata instead of
/// statting every created child.
fn create_dir_direct(
    path: &Path,
    desired_mode: u32,
    cached_umask: Option<u32>,
    phases: kernel::Phases<'_>,
) -> Result<(bool, bool), EffectError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let deferred = needs_deferred_dir_mode(desired_mode);
        let create_mode = if deferred { 0o700 } else { desired_mode };
        phases
            .operation(kernel::effect::EFFECT_CREATE_DIRECTORY, || {
                fs::DirBuilder::new().mode(create_mode).create(path)
            })
            .map_err(|e| EffectError::from_io("mkdir", path, &e))?;

        let expected_now = create_mode & 0o7777;
        if let Some(umask) = cached_umask {
            // `mkdir(2)` applies `~umask` and ignores special bits (`0o7000`).
            // When `(expected_now & (umask | 0o7000)) == 0`, ZERO `lstat` and ZERO `chmod`!
            if (expected_now & (umask | 0o7000)) != 0 {
                phases
                    .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                        fs::set_permissions(path, Permissions::from_mode(expected_now))
                    })
                    .map_err(|e| EffectError::from_io("chmod_created_dir", path, &e))?;
                Ok((true, deferred))
            } else {
                Ok((false, deferred))
            }
        } else {
            // Fallback when process umask is unavailable (non-Linux Unix or unmounted /proc).
            let actual = phases
                .operation(kernel::effect::OBSERVE_METADATA, || {
                    fs::symlink_metadata(path)
                })
                .map_err(|e| EffectError::from_io("stat_created_dir", path, &e))?
                .permissions()
                .mode()
                & 0o7777;
            if actual != expected_now {
                phases
                    .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                        fs::set_permissions(path, Permissions::from_mode(expected_now))
                    })
                    .map_err(|e| EffectError::from_io("chmod_created_dir", path, &e))?;
                Ok((true, deferred))
            } else {
                Ok((false, deferred))
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (desired_mode, cached_umask);
        phases
            .operation(kernel::effect::EFFECT_CREATE_DIRECTORY, || {
                fs::create_dir(path)
            })
            .map_err(|e| EffectError::from_io("mkdir", path, &e))?;
        Ok((false, false))
    }
}

fn set_unix_mode(
    path: &Path,
    mode: u32,
    rel: &Path,
    phases: kernel::Phases<'_>,
) -> Result<(), EffectError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        phases
            .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                fs::set_permissions(path, Permissions::from_mode(mode & 0o7777))
            })
            .map_err(|e| EffectError::from_io("chmod_dir", rel, &e))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode, rel, phases);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrivatePlacementDecision {
    Tier1Sibling,
    Tier2Wrapper,
    Ineligible {
        reason: &'static str,
        unsupported: bool,
    },
}

#[inline]
const fn effective_publication_policy(
    mode: CreateMode,
    scope_default: PublicationPolicy,
) -> PublicationPolicy {
    mode.resolve_publication_policy(scope_default)
}

/// Evaluate RFC1 Section 4.4's two-tier private placement preconditions BEFORE relaxing the
/// parent or creating any stage directory.
///
/// - **Tier 1 (Private parent):** `uid == euid && (parent_mode & 0o7777) == 0o700` (supports
///   read-only `0550` payload roots because rename stays inside the same `0700` parent).
/// - **Tier 2 (`0700` wrapper):** `uid == euid && (parent_mode & 0o022) == 0` AND owner-writable
///   payload root (`desired_mode & 0o200 != 0`).
/// - **Ineligible:** Tier 2 parent + read-only (`0550`) payload root; group/world-writable parent
///   (`0775`/`0777`); foreign UID; or unavailable verified no-replace rename primitive.
fn evaluate_private_placement(
    parent_dir: &Path,
    desired_mode: u32,
    rel: &Path,
) -> Result<PrivatePlacementDecision, EffectError> {
    if !platform::supports_atomic_noreplace_rename() {
        return Ok(PrivatePlacementDecision::Ineligible {
            reason: "verified atomic no-replace rename is unsupported on this platform",
            unsupported: true,
        });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let parent_meta = fs::symlink_metadata(parent_dir)
            .map_err(|e| EffectError::from_io("stat_private_parent", rel, &e))?;
        let euid = platform::effective_uid();
        if parent_meta.uid() != euid {
            return Ok(PrivatePlacementDecision::Ineligible {
                reason: "parent directory is not owned by the effective user",
                unsupported: false,
            });
        }
        let parent_mode = parent_meta.mode() & 0o7777;
        if parent_mode == 0o700 {
            return Ok(PrivatePlacementDecision::Tier1Sibling);
        }
        if (parent_mode & 0o022) != 0 {
            return Ok(PrivatePlacementDecision::Ineligible {
                reason: "parent directory is group- or world-writable",
                unsupported: false,
            });
        }
        if (desired_mode & 0o200) == 0 {
            return Ok(PrivatePlacementDecision::Ineligible {
                reason: "read-only payload root is ineligible for Tier 2 wrapper publication without PublishThenRestrictRoot",
                unsupported: false,
            });
        }
        Ok(PrivatePlacementDecision::Tier2Wrapper)
    }
    #[cfg(not(unix))]
    {
        let _ = (parent_dir, desired_mode, rel);
        Ok(PrivatePlacementDecision::Ineligible {
            reason: "verified atomic no-replace rename is unsupported on this platform",
            unsupported: true,
        })
    }
}

static STAGE_DIR_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn create_exclusive_stage_dir(
    parent: &Path,
    prefix: &str,
    rel: &Path,
    final_name: Option<&OsStr>,
    avoid_names: &[OsString],
    cached_umask: Option<u32>,
    phases: kernel::Phases<'_>,
) -> Result<PathBuf, EffectError> {
    use std::sync::atomic::Ordering;
    let pid = std::process::id();

    for _ in 0..10_000 {
        let seq = STAGE_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("{prefix}{pid}-{seq}");
        let candidate_name = OsStr::new(&name);
        if final_name == Some(candidate_name)
            || avoid_names.iter().any(|n| n.as_os_str() == candidate_name)
        {
            continue;
        }
        let candidate = parent.join(&name);
        #[cfg(unix)]
        let create_res = phases.operation(kernel::effect::EFFECT_STAGE_ARENA, || {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&candidate)
        });
        #[cfg(not(unix))]
        let create_res = phases.operation(kernel::effect::EFFECT_STAGE_ARENA, || {
            fs::create_dir(&candidate)
        });

        match create_res {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let needs_chmod = match cached_umask {
                        Some(umask) => (0o700 & umask) != 0,
                        None => {
                            let actual = phases
                                .operation(kernel::effect::OBSERVE_METADATA, || {
                                    fs::symlink_metadata(&candidate)
                                })
                                .map_err(|e| EffectError::from_io("stat_stage_dir", rel, &e))?
                                .permissions()
                                .mode()
                                & 0o7777;
                            actual != 0o700
                        }
                    };
                    if needs_chmod {
                        phases
                            .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                                fs::set_permissions(&candidate, Permissions::from_mode(0o700))
                            })
                            .map_err(|e| EffectError::from_io("chmod_stage_dir", rel, &e))?;
                    }
                }
                return Ok(candidate);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(EffectError::from_io("create_stage_dir", rel, &e)),
        }
    }

    Err(EffectError::collision(
        "create_stage_dir",
        rel,
        "exhausted exclusive stage directory name attempts",
    ))
}

#[inline]
const fn payload_kind(payload: &LeafPayload) -> Kind {
    match payload {
        LeafPayload::File { .. } => Kind::File,
        LeafPayload::Symlink { .. } => Kind::Symlink,
    }
}

#[inline]
fn payload_metadata(payload: &LeafPayload) -> Option<&Metadata> {
    match payload {
        LeafPayload::File { metadata, .. } => Some(metadata),
        LeafPayload::Symlink { metadata, .. } => metadata.as_deref(),
    }
}

/// Re-probe `(donor_path, target_path)` after a sharing or inode-privacy repair and validate
/// it against `plan`.
///
/// - When `plan.verify_extents` is `false` (pure-metadata [`SharingPolicy::EnsurePrivateInode`]):
///   checks `DistinctPrivateInode` strictly via `symlink_metadata` (`probe_pair_inode_relation_fresh`)
///   with ZERO `FIEMAP` syscalls and ZERO `repair_verification_probes`; returns `Ok(false)` on
///   success (never falsely crediting `sharing_repairs_verified`) or increments
///   `sharing_verification_unmet` on failure.
/// - When `plan.verify_extents` is `true` ([`SharingPolicy::VerifyRepairedShared`]):
///   increments `repair_verification_probes` and calls `probe_pair_sharing_verify_repaired`
///   (fresh target `FIEMAP_FLAG_SYNC` compared against the same-group cached `Ready` donor
///   extent map when `ObjectStamp` still matches under the stable-layout assumption, or a fresh
///   donor probe otherwise). Returns `Ok(true)` when `FullyShared` (or vacuous empty/sparse)
///   plus required inode privacy is confirmed; returns `Ok(false)` when a privacy-only repair
///   on a non-`BackendUnavailable` `Unknown` file (under `on_unknown: Keep`) satisfied
///   `DistinctPrivateInode` while leaving physical extent sharing unknown.
#[allow(clippy::too_many_arguments)]
fn verify_repaired_pair(
    donor_slot_idx: usize,
    donor_path: &Path,
    target_path: &Path,
    rel: &Path,
    plan: SharingRenewalPlan,
    donor_sharing: &mut DonorSharingCache,
    resources: &ObservationResources,
    accounting: &mut ScopeAccounting,
) -> Result<bool, EffectError> {
    if !plan.verify_extents {
        let inode = match probe_pair_inode_relation_fresh(donor_path, target_path) {
            Ok(Some(inode)) => inode,
            Ok(None) => {
                accounting.sharing_mut().sharing_verification_unmet += 1;
                return Err(EffectError::refused(
                    "verify_privacy",
                    rel,
                    "post-repair inode privacy verification found non-regular file",
                ));
            }
            Err(err) => {
                accounting.sharing_mut().sharing_verification_unmet += 1;
                return Err(EffectError::from_pair_probe("verify_privacy", rel, &err));
            }
        };
        if plan.require_private_inode && inode == InodeRelation::Unavailable {
            accounting.sharing_mut().sharing_verification_unmet += 1;
            return Err(EffectError::unsupported(
                "verify_privacy",
                rel,
                "inode privacy inspection requires Unix inode/link-count metadata",
            ));
        }
        if plan.require_private_inode && inode != InodeRelation::DistinctPrivateInode {
            accounting.sharing_mut().sharing_verification_unmet += 1;
            return Err(EffectError::refused(
                "verify_privacy",
                rel,
                format!("post-repair inode privacy verification unmet: inode={inode:?}"),
            ));
        }
        return Ok(false);
    }

    accounting.sharing_mut().repair_verification_probes += 1;
    let fresh = match probe_pair_sharing_verify_repaired(
        donor_slot_idx,
        donor_path,
        target_path,
        donor_sharing,
        resources,
    ) {
        Ok(Some(pair)) => pair,
        Ok(None) => {
            accounting.sharing_mut().sharing_verification_unmet += 1;
            return Err(EffectError::refused(
                "verify_sharing",
                rel,
                "post-repair sharing verification found non-regular or unequal-length file",
            ));
        }
        Err(err) => {
            accounting.sharing_mut().sharing_verification_unmet += 1;
            return Err(EffectError::from_pair_probe("verify_sharing", rel, &err));
        }
    };

    if plan.require_private_inode && fresh.inode == InodeRelation::Unavailable {
        accounting.sharing_mut().sharing_verification_unmet += 1;
        return Err(EffectError::unsupported(
            "verify_sharing",
            rel,
            "inode privacy inspection requires Unix inode/link-count metadata",
        ));
    }

    let privacy_ok =
        !plan.require_private_inode || fresh.inode == InodeRelation::DistinctPrivateInode;
    let sharing_established = matches!(
        fresh.verdict,
        SharingVerdict::FullyShared { .. }
            | SharingVerdict::VacuousEmpty
            | SharingVerdict::VacuousSparseHoles
    );
    let sharing_ok = sharing_established
        || (!plan.require_shared_extents
            && matches!(
                fresh.verdict,
                SharingVerdict::Unknown(reason) if reason != SharingUnknownReason::BackendUnavailable
            ));

    if !privacy_ok || !sharing_ok {
        accounting.sharing_mut().sharing_verification_unmet += 1;
        return Err(EffectError::refused(
            "verify_sharing",
            rel,
            format!(
                "post-repair sharing verification unmet: verdict={:?}, inode={:?}",
                fresh.verdict, fresh.inode
            ),
        ));
    }

    Ok(sharing_established)
}

/// Publish an already-prepared sibling stage leaf into `dst` after the doomed directory at
/// `dst` has been removed.
///
/// Prefers kernel `atomic_noreplace_rename` (`RENAME_NOREPLACE` / `RENAME_EXCL`) so an
/// unexpected concurrent collider at `dst` is preserved untouched and reported as
/// `EffectErrorKind::Collision` rather than silently overwritten. Falls back to `fs::rename`
/// only when the platform or filesystem reports `AtomicRenameError::Unsupported` (e.g.
/// Windows or filesystems lacking `renameat2(RENAME_NOREPLACE)`).
fn publish_staged_collapse_leaf(
    stage_slot: &Path,
    dst: &Path,
    rel: &Path,
    phases: kernel::Phases<'_>,
) -> Result<(), EffectError> {
    match phases.operation(kernel::effect::EFFECT_PUBLISH, || {
        platform::atomic_noreplace_rename(stage_slot, dst)
    }) {
        Ok(()) => Ok(()),
        Err(platform::AtomicRenameError::AlreadyExists(e)) => Err(EffectError::collision(
            "collapse_publish_rename",
            rel,
            e.to_string(),
        )),
        Err(platform::AtomicRenameError::Unsupported(_)) => phases
            .operation(kernel::effect::EFFECT_PUBLISH, || {
                fs::rename(stage_slot, dst)
            })
            .map_err(|e| EffectError::from_io("collapse_publish_rename", rel, &e)),
        Err(platform::AtomicRenameError::Io(e)) => {
            Err(EffectError::from_io("collapse_publish_rename", rel, &e))
        }
    }
}

/// Returns `true` when regular-file installation under `policy` operates directly on an
/// already-open donor `File` descriptor (`Copy` on all platforms, plus `ReflinkRequired` and
/// `ReflinkOrCopy` on Linux via `ioctl(FICLONE)`).
///
/// Returns `false` on non-Linux platforms for `ReflinkRequired` / `ReflinkOrCopy`, where
/// `reflink_copy` uses path-only OS clone primitives.
#[inline]
const fn uses_handle_based_file_install(policy: CopyPolicy) -> bool {
    matches!(policy, CopyPolicy::Copy) || cfg!(target_os = "linux")
}

/// Exclusively install a staged replacement leaf in `parent` using kernel `O_CREAT | O_EXCL` /
/// `symlink(2)` with `EEXIST` retry (zero TOCTOU `symlink_metadata` pre-check race), reusing
/// `stage_buf` across replacements and collision retries so steady-state staging allocates zero
/// path or name heap buffers.
///
/// On `Ok(progress)`, `stage_buf` holds the created sibling stage path.
#[allow(clippy::too_many_arguments)]
fn install_staged_sibling_leaf_into(
    parent: &Path,
    prefix: &str,
    rel: &Path,
    payload: &LeafPayload,
    options: &ScopeOptions,
    phases: kernel::Phases<'_>,
    stage_buf: &mut PathBuf,
    cached_pid: &mut u32,
) -> Result<Progress, EffectError> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let pid = LeafPathScratch::cached_pid(cached_pid);

    match payload {
        LeafPayload::File {
            source_abs,
            metadata,
            xattrs,
        } if uses_handle_based_file_install(options.copy_policy) => {
            // Open the donor regular file once before exclusive slot creation so even a stage
            // name collision retry reuses the same open handle with zero extra donor opens.
            let mut source = phases
                .operation(kernel::effect::OBSERVE_OPEN_SOURCE, || {
                    File::open(source_abs)
                })
                .map_err(|e| EffectError::from_io("open_donor", rel, &e).on_donor())?;
            for _ in 0..10_000 {
                let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
                write_stage_leaf_path(stage_buf, parent, prefix, pid, seq);
                match install_opened_file_direct(
                    &mut source,
                    stage_buf,
                    rel,
                    metadata,
                    xattrs.as_deref(),
                    options.copy_policy,
                    options.postcheck,
                    &options.faults,
                    phases,
                ) {
                    Ok(progress) => return Ok(progress),
                    Err(err) if err.kind == super::policy::EffectErrorKind::Collision => continue,
                    Err(err) => return Err(err),
                }
            }
        }
        _ => {
            for _ in 0..10_000 {
                let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
                write_stage_leaf_path(stage_buf, parent, prefix, pid, seq);
                match install_leaf_direct(stage_buf, rel, payload, options, phases) {
                    Ok(progress) => return Ok(progress),
                    Err(err) if err.kind == super::policy::EffectErrorKind::Collision => continue,
                    Err(err) => return Err(err),
                }
            }
        }
    }

    Err(EffectError::collision(
        "reserve_staged_leaf",
        rel,
        "exhausted exclusive sibling leaf staging attempts",
    ))
}

/// Direct leaf installation (`O_CREAT | O_EXCL` + clone/copy/symlink respecting `CopyPolicy` & `Postcheck`).
fn install_leaf_direct(
    dst: &Path,
    rel: &Path,
    payload: &LeafPayload,
    options: &ScopeOptions,
    phases: kernel::Phases<'_>,
) -> Result<Progress, EffectError> {
    match payload {
        LeafPayload::Symlink {
            link_target,
            metadata,
            xattrs,
        } => {
            phases
                .operation(kernel::effect::EFFECT_SYMLINK, || {
                    platform::symlink(link_target, dst, metadata.as_deref())
                })
                .map_err(|e| EffectError::from_io("create_symlink", rel, &e))?;
            if let Some(desired) = xattrs.as_deref()
                && let Err(mut err) =
                    apply_xattrs_with_policy(dst, rel, &desired.xattrs, desired.policy, false)
            {
                if let Err(rm_err) =
                    remove_target_leaf(dst, Kind::Symlink, metadata.as_deref(), phases)
                    && rm_err.kind() != io::ErrorKind::NotFound
                {
                    err.push_secondary(EffectError::from_io(
                        "cleanup_partial_symlink",
                        rel,
                        &rm_err,
                    ));
                }
                return Err(err);
            }
            Ok(Progress {
                symlinks_created: 1,
                ..Progress::default()
            })
        }
        LeafPayload::File {
            source_abs,
            metadata,
            xattrs,
        } => {
            if uses_handle_based_file_install(options.copy_policy) {
                let mut source = phases
                    .operation(kernel::effect::OBSERVE_OPEN_SOURCE, || {
                        File::open(source_abs)
                    })
                    .map_err(|e| EffectError::from_io("open_donor", rel, &e).on_donor())?;
                install_opened_file_direct(
                    &mut source,
                    dst,
                    rel,
                    metadata,
                    xattrs.as_deref(),
                    options.copy_policy,
                    options.postcheck,
                    &options.faults,
                    phases,
                )
            } else {
                options.faults.check_clone(rel)?;
                install_path_clone_file_direct(
                    source_abs,
                    dst,
                    rel,
                    metadata,
                    xattrs.as_deref(),
                    options.copy_policy,
                    options.postcheck,
                    phases,
                )
            }
        }
    }
}

/// Install a regular file from an already-open donor `File` descriptor using `O_CREAT | O_EXCL`
/// on `dst`, performing copy, Linux `ioctl(FICLONE)`, or `ReflinkOrCopy` fallback on the same
/// open donor handle with zero second donor open.
#[allow(clippy::too_many_arguments)]
fn install_opened_file_direct(
    source: &mut File,
    dst: &Path,
    rel: &Path,
    metadata: &Metadata,
    xattrs: Option<&DesiredXattrs>,
    policy: CopyPolicy,
    postcheck: Postcheck,
    faults: &StreamFaults,
    phases: kernel::Phases<'_>,
) -> Result<Progress, EffectError> {
    // Check injected clone/install fault after donor open (and after target retirement on
    // `DirectReplace`) so it models a post-open installation failure rather than a pre-open error.
    faults.check_clone(rel)?;
    let operation = if policy == CopyPolicy::Copy {
        "copy_file"
    } else {
        "reflink_file"
    };
    let mut open = OpenOptions::new();
    open.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Owner-only initial creation mode (`0600`) before `preserve_direct_file` applies
        // exact donor permissions via `fchmod` (0 extra syscalls!).
        open.mode(0o600);
    }
    let mut output = phases
        .operation(kernel::effect::EFFECT_OPEN_OUTPUT, || open.open(dst))
        .map_err(|e| EffectError::from_io("create_file_excl", rel, &e))?;
    // Strictly AFTER `create_new(true)` succeeded, we exclusively created `dst`.
    // Clean up `dst` on any subsequent failure so partial files never leak,
    // while NEVER deleting a pre-existing collider when `create_new(true)` fails!
    let res: Result<Option<u64>, EffectError> = (|| {
        let copied = if policy == CopyPolicy::Copy {
            Some(
                phases
                    .operation(kernel::effect::EFFECT_COPY, || {
                        io::copy(source, &mut output)
                    })
                    .map_err(|e| EffectError::from_io(operation, rel, &e))?,
            )
        } else {
            #[cfg(target_os = "linux")]
            {
                match phases.operation(kernel::effect::EFFECT_CLONE, || {
                    rustix::fs::ioctl_ficlone(&output, &*source).map_err(io::Error::from)
                }) {
                    Ok(()) => None,
                    Err(e)
                        if policy == CopyPolicy::ReflinkOrCopy
                            && !matches!(
                                e.kind(),
                                io::ErrorKind::NotFound
                                    | io::ErrorKind::PermissionDenied
                                    | io::ErrorKind::AlreadyExists
                            ) =>
                    {
                        phases
                            .operation(kernel::effect::EFFECT_TRUNCATE, || output.set_len(0))
                            .map_err(|e| EffectError::from_io("truncate_fallback", rel, &e))?;
                        Some(
                            phases
                                .operation(kernel::effect::EFFECT_COPY, || {
                                    io::copy(source, &mut output)
                                })
                                .map_err(|e| EffectError::from_io(operation, rel, &e))?,
                        )
                    }
                    Err(e) => return Err(EffectError::from_io(operation, rel, &e)),
                }
            }
            #[cfg(not(target_os = "linux"))]
            unreachable!("handle-based reflink is only used on Linux")
        };
        if let Some(desired) = xattrs {
            apply_xattrs_with_policy(dst, rel, &desired.xattrs, desired.policy, false)?;
        }
        preserve_direct_file(&output, metadata, rel, postcheck, phases)?;
        Ok(copied)
    })();
    let copied = match res {
        Ok(copied) => copied,
        Err(mut e) => {
            drop(output);
            if let Err(rm_err) =
                phases.operation(kernel::effect::EFFECT_REMOVE_LEAF, || fs::remove_file(dst))
                && rm_err.kind() != io::ErrorKind::NotFound
            {
                e.push_secondary(EffectError::from_io("cleanup_partial_file", rel, &rm_err));
            }
            return Err(e);
        }
    };
    Ok(file_install_progress(copied, metadata.len()))
}

/// Path-only clone fallback for non-Linux platforms where `reflink_copy` takes paths instead
/// of open file descriptors.
#[allow(clippy::too_many_arguments)]
fn install_path_clone_file_direct(
    from: &Path,
    dst: &Path,
    rel: &Path,
    metadata: &Metadata,
    xattrs: Option<&DesiredXattrs>,
    policy: CopyPolicy,
    postcheck: Postcheck,
    phases: kernel::Phases<'_>,
) -> Result<Progress, EffectError> {
    let copied = phases
        .operation(
            kernel::effect::EFFECT_CLONE_OR_COPY_BACKEND,
            || match policy {
                CopyPolicy::ReflinkRequired => reflink_copy::reflink(from, dst).map(|()| None),
                CopyPolicy::ReflinkOrCopy => reflink_copy::reflink_or_copy(from, dst),
                CopyPolicy::Copy => unreachable!("Copy always uses handle-based install"),
            },
        )
        .map_err(|e| EffectError::from_io("reflink_file", rel, &e))?;
    // Strictly AFTER `reflink`/`reflink_or_copy` actually created `dst`:
    let res: Result<(), EffectError> = (|| {
        phases
            .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                fs::set_permissions(dst, platform::writable(metadata.permissions(), false))
            })
            .map_err(|e| EffectError::from_io("chmod_file", rel, &e))?;
        if let Some(desired) = xattrs {
            apply_xattrs_with_policy(dst, rel, &desired.xattrs, desired.policy, true)?;
        }
        let output = phases
            .operation(kernel::effect::EFFECT_OPEN_OUTPUT, || {
                OpenOptions::new().read(true).write(true).open(dst)
            })
            .map_err(|e| EffectError::from_io("open_file", rel, &e))?;
        preserve_direct_file(&output, metadata, rel, postcheck, phases)
    })();
    if let Err(mut e) = res {
        if let Err(rm_err) =
            phases.operation(kernel::effect::EFFECT_REMOVE_LEAF, || fs::remove_file(dst))
            && rm_err.kind() != io::ErrorKind::NotFound
        {
            e.push_secondary(EffectError::from_io("cleanup_partial_file", rel, &rm_err));
        }
        return Err(e);
    }
    Ok(file_install_progress(copied, metadata.len()))
}

#[inline]
fn file_install_progress(copied: Option<u64>, file_len: u64) -> Progress {
    match copied {
        Some(bytes) => Progress {
            files_copied: 1,
            bytes_copied: bytes,
            ..Progress::default()
        },
        None => Progress {
            files_reflinked: 1,
            bytes_reflinked: file_len,
            ..Progress::default()
        },
    }
}

/// Apply `desired` xattrs on `dst` according to `policy` (`Disabled` / `BestEffort` / `Require`).
/// Returns `Ok(true)` if any xattr was written or removed, `Ok(false)` if unchanged or ignored.
fn apply_xattrs_with_policy(
    dst: &Path,
    rel: &Path,
    desired: &XattrSet,
    policy: XattrSyncPolicy,
    remove_stale: bool,
) -> Result<bool, EffectError> {
    let Some(ns) = policy.namespace() else {
        return Ok(false);
    };
    if !remove_stale && desired.is_empty() {
        return Ok(false);
    }
    match platform::apply_xattrs_nofollow(dst, desired, ns, remove_stale) {
        Ok(platform::XattrApplyOutcome::Applied { set, removed }) => Ok(set > 0 || removed > 0),
        Ok(platform::XattrApplyOutcome::Unsupported) => {
            if policy.is_required() {
                Err(EffectError::unsupported(
                    "apply_xattrs",
                    rel,
                    "extended attributes are unsupported on target entry or filesystem",
                ))
            } else {
                Ok(false)
            }
        }
        Err(err) => Err(EffectError::from_io("apply_xattrs", rel, &err)),
    }
}

/// Apply xattrs in-place on a retained target entry (`BoundAction::ConformXattrs`), refusing
/// multiply linked regular files (`nlink > 1`) or donor-aliased inodes before any write, and
/// temporarily relaxing a private (`nlink == 1`) read-only regular file's write bit if Linux
/// `MAY_WRITE` denies `lsetxattr` / `lremovexattr` on a `0o444` file.
fn apply_xattrs_in_place(
    dst: &Path,
    observed: ObservedLeafMeta<'_>,
    rel: &Path,
    desired: &XattrSet,
    policy: XattrSyncPolicy,
) -> Result<(bool, Option<EffectError>), EffectError> {
    if policy.namespace().is_none() {
        return Ok((false, None));
    }
    #[cfg(unix)]
    let owned_dst_meta;
    #[cfg(unix)]
    let dst_meta: &Metadata = {
        use std::os::unix::fs::MetadataExt;
        let dst_meta = match observed.target_meta {
            Some(meta) => meta,
            None => {
                owned_dst_meta = fs::symlink_metadata(dst)
                    .map_err(|e| EffectError::from_io("conform_xattrs", rel, &e))?;
                &owned_dst_meta
            }
        };
        if dst_meta.file_type().is_file() && dst_meta.nlink() > 1 {
            return Err(EffectError::refused(
                "conform_xattrs",
                rel,
                "refusing in-place extended attribute write on multiply linked regular file (nlink > 1); renew/replace to privatize",
            ));
        }
        let dst_id = (dst_meta.dev(), dst_meta.ino());
        if let Some(src_meta) = observed.donor_meta {
            if dst_id == (src_meta.dev(), src_meta.ino()) {
                return Err(EffectError::refused(
                    "conform_xattrs",
                    rel,
                    "refusing in-place extended attribute write on donor-aliased inode; renew/replace to privatize",
                ));
            }
        } else if let Some(src) = observed.donor_abs
            && let Ok(src_meta) = fs::symlink_metadata(src)
            && dst_id == (src_meta.dev(), src_meta.ino())
        {
            return Err(EffectError::refused(
                "conform_xattrs",
                rel,
                "refusing in-place extended attribute write on donor-aliased inode; renew/replace to privatize",
            ));
        }
        dst_meta
    };
    #[cfg(not(unix))]
    let _ = observed;

    match apply_xattrs_with_policy(dst, rel, desired, policy, true) {
        Ok(changed) => Ok((changed, None)),
        #[cfg(unix)]
        Err(err)
            if matches!(
                err.kind,
                super::policy::EffectErrorKind::Io {
                    kind: io::ErrorKind::PermissionDenied,
                    ..
                }
            ) =>
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            if dst_meta.file_type().is_file()
                && dst_meta.nlink() == 1
                && (dst_meta.mode() & 0o200) == 0
            {
                let orig = dst_meta.permissions();
                let writable = Permissions::from_mode((dst_meta.mode() & 0o7777) | 0o200);
                if fs::set_permissions(dst, writable).is_ok() {
                    let res = apply_xattrs_with_policy(dst, rel, desired, policy, true);
                    let restore_res = fs::set_permissions(dst, orig)
                        .map_err(|e| EffectError::from_io("restore_file_permissions", rel, &e));
                    match (res, restore_res) {
                        (Ok(changed), Ok(())) => return Ok((changed, None)),
                        (Ok(changed), Err(restore_err)) => {
                            return Ok((
                                changed,
                                Some(
                                    restore_err.with_disposition(
                                        FailureDisposition::PublishedCleanupFailed,
                                    ),
                                ),
                            ));
                        }
                        (Err(mut primary_err), Err(restore_err)) => {
                            primary_err.push_secondary(restore_err);
                            return Err(primary_err);
                        }
                        (Err(primary_err), Ok(())) => return Err(primary_err),
                    }
                }
            }
            Err(err)
        }
        Err(err) => Err(err),
    }
}

fn preserve_direct_file(
    output: &File,
    metadata: &Metadata,
    rel: &Path,
    postcheck: Postcheck,
    phases: kernel::Phases<'_>,
) -> Result<(), EffectError> {
    let modified = metadata
        .modified()
        .map_err(|e| EffectError::from_io("read_source_mtime", rel, &e).on_donor())?;
    phases
        .operation(kernel::effect::EFFECT_SET_MTIME, || {
            output.set_modified(modified)
        })
        .map_err(|e| EffectError::from_io("set_file_mtime", rel, &e))?;
    if postcheck == Postcheck::Mtime {
        let actual = phases
            .operation(kernel::effect::OBSERVE_METADATA, || {
                output.metadata().and_then(|m| m.modified())
            })
            .map_err(|e| EffectError::from_io("verify_file_mtime", rel, &e))?;
        if modified != actual {
            return Err(EffectError::new(
                "verify_file_mtime",
                rel,
                "target cannot represent exact source modification time",
            ));
        }
    }
    phases
        .operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
            output.set_permissions(metadata.permissions())
        })
        .map_err(|e| EffectError::from_io("set_file_permissions", rel, &e))
}

/// Recursively remove an exclusively owned unpublished stage directory, first relaxing any
/// finalized read-only (`0550`) interior subdirectories to `0700`.
pub(crate) fn make_tree_writable_and_remove(root: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(root) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if meta.is_dir() {
        let _ = fs::set_permissions(root, platform::writable(meta.permissions(), true));
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            make_tree_writable_and_remove(&entry.path())?;
        }
        fs::remove_dir(root)?;
    } else {
        platform::remove_leaf(root, Kind::from_metadata(&meta), Some(&meta))?;
    }
    Ok(())
}

/// Read-only `ObservationPolicy` adapter used by `Collapse` preflight on the exact same `Walker`.
struct CollapsePreflightPolicy<'a, P: ObservationPolicy> {
    inner: &'a P,
    original_lane: usize,
    base_rel: PathBuf,
    initial_ctx: P::Context,
}

impl<P: ObservationPolicy> ObservationPolicy for CollapsePreflightPolicy<'_, P> {
    type Context = P::Context;

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> Result<RootAdmission<Self::Context>, PolicyError> {
        if root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new(
                "collapse preflight target is not a directory",
            ));
        }
        Ok(RootAdmission::Enter {
            context: self.initial_ctx.clone(),
            sides: Sides::TARGET_ONLY,
        })
    }

    fn names(
        &self,
        ctx: &Self::Context,
        parent: &Path,
        name: &OsStr,
        presence: SidePresence,
        early: EarlyHints,
    ) -> NameAdmission {
        let shifted = join_rel(&self.base_rel, parent);
        self.inner.names(ctx, &shifted, name, presence, early)
    }

    fn shape(
        &self,
        ctx: &Self::Context,
        input: ShapeInput<'_>,
    ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
        let shifted = join_rel(&self.base_rel, input.parent_rel);
        let shifted_input = ShapeInput {
            lane: self.original_lane,
            parent_rel: &shifted,
            ..input
        };
        let decision = self.inner.shape(ctx, shifted_input)?;
        if decision.assessment == diff_dirs_tree_inspect::observation::Assessment::Omit {
            return Err(PolicyError::new(format!(
                "collapse refused: preserved descendant {:?}",
                shifted.join(input.name)
            )));
        }
        let child_ctx = decision
            .default_descent
            .as_ref()
            .map(|d| d.context.clone())
            .unwrap_or_else(|| ctx.clone());
        let mut out = ShapeDecision::compare(
            diff_dirs_tree_inspect::ComparisonRecipe::stat_key(),
            decision.demands,
        );
        if input.target_kind == Available::Present(Kind::Directory) {
            out = out.with_descent(Sides::TARGET_ONLY, child_ctx);
        }
        Ok(out)
    }

    fn validate_lane(
        &self,
        lane: &diff_dirs_tree_inspect::observation::ObservedLane<'_, Self::Context>,
    ) -> Result<(), diff_dirs_tree_inspect::Error> {
        let rebased = lane.rebased(self.original_lane, &self.base_rel);
        self.inner.validate_lane(&rebased.as_observed())
    }
}

fn preflight_lane_error_to_effect(
    base_rel: &Path,
    err: &diff_dirs_tree_compare::LaneError,
) -> EffectError {
    let logical_rel = join_rel(base_rel, &err.relative);
    if let Some(src) = &err.source {
        match src.as_ref() {
            diff_dirs_tree_inspect::Error::Io { source, .. } => {
                return EffectError::from_io("collapse_preflight", logical_rel, source);
            }
            diff_dirs_tree_inspect::Error::UnsupportedEntry { .. } => {
                return EffectError::unsupported(
                    "collapse_preflight",
                    logical_rel,
                    err.message.clone(),
                );
            }
            _ => {}
        }
    }
    EffectError::refused("collapse_preflight", logical_rel, err.message.clone())
}

/// Bounded read-only preflight pass on `Walker` for `EffectAction::Collapse`.
/// Verifies zero preserved/pruned/refused descendants inside `target_dir` BEFORE
/// deleting any child or changing any directory permissions.
fn collapse_preflight_on_walker<'p, P, E>(
    obs_policy: &'p P,
    eff_policy: &E,
    original_lane: usize,
    base_rel: &Path,
    target_dir: &Path,
    initial_ctx: P::Context,
    route_validation: RouteValidation,
) -> Result<(), EffectError>
where
    P: ObservationPolicy,
    E: EffectPolicy<P::Context>,
{
    let adapter = CollapsePreflightPolicy {
        inner: obs_policy,
        original_lane,
        base_rel: base_rel.to_path_buf(),
        initial_ctx,
    };
    let mut walker = Walker::<CollapsePreflightPolicy<'p, P>, (), ()>::bind_roots_with_config(
        adapter,
        target_dir, // Unused because `sides = TARGET_ONLY` (0 donor syscalls)
        vec![LaneSpec::new(target_dir)],
        WalkerConfig {
            route_validation,
            ..WalkerConfig::default()
        },
    )
    .map_err(|e| EffectError::new("collapse_preflight", base_rel, e.to_string()))?;

    while let Some(step) = walker
        .next_step()
        .map_err(|e| EffectError::new("collapse_preflight", base_rel, e.to_string()))?
    {
        match step {
            Step::Group(visit) => {
                if let Some(lane) = visit.lane(0) {
                    if lane.pruned_names() > 0 {
                        let sub = join_rel(base_rel, visit.relative());
                        return Err(EffectError::refused(
                            "collapse_preflight",
                            sub,
                            "collapse refused: target directory contains policy-preserved descendant",
                        ));
                    }
                    let rebased = lane.rebased(original_lane, base_rel);
                    let rebased_lane = rebased.as_observed();
                    let ctx = rebased_lane.context();
                    for idx in 0..rebased_lane.len() {
                        let entry = rebased_lane.entry(idx);
                        eff_policy.check_collapse_descendant(
                            original_lane,
                            ctx,
                            entry.rel,
                            entry,
                        )?;
                    }
                }
                visit.commit_default();
            }
            Step::Finish(_) => {}
            Step::Cleanup(cleanup) => {
                return Err(preflight_lane_error_to_effect(
                    base_rel,
                    &cleanup.primary_error,
                ));
            }
        }
    }

    if let Some(LaneOutcome::Failed { primary, .. }) = walker.lane_outcome(0) {
        return Err(preflight_lane_error_to_effect(base_rel, primary));
    }
    Ok(())
}

/// Target-only `ObservationPolicy` for bottom-up subtree removal after `Collapse` preflight succeeds.
struct TargetOnlyRemovalPolicy;

impl ObservationPolicy for TargetOnlyRemovalPolicy {
    type Context = ();

    fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        if root.target_kind != Some(Kind::Directory) {
            return Err(PolicyError::new(
                "collapse removal target is not a directory",
            ));
        }
        Ok(RootAdmission::Enter {
            context: (),
            sides: Sides::TARGET_ONLY,
        })
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let mut decision = ShapeDecision::compare(
            diff_dirs_tree_inspect::ComparisonRecipe::stat_key(),
            diff_dirs_tree_inspect::SideDemands::default(),
        );
        if input.target_kind == Available::Present(Kind::Directory) {
            decision = decision.with_descent(Sides::TARGET_ONLY, ());
        }
        Ok(decision)
    }
}

#[derive(Default)]
struct CollapseRemoveAcc {
    planned: u64,
    progress: Progress,
    visible_count: usize,
    mutated: bool,
}

struct CollapseDirState {
    abs: PathBuf,
    relaxed_orig: Option<Permissions>,
}

fn restore_collapse_dir_permissions(
    state: &mut CollapseDirState,
    rel: &Path,
    faults: &StreamFaults,
    phases: kernel::Phases<'_>,
    acc: &mut CollapseRemoveAcc,
    secondary: &mut Vec<EffectError>,
) {
    let Some(orig) = state.relaxed_orig.take() else {
        return;
    };
    if !state.abs.exists() {
        return;
    }
    let injected = faults.check_cleanup(rel);
    match phases.operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
        fs::set_permissions(&state.abs, orig)
    }) {
        Ok(()) => {
            acc.progress.directory_permissions_set += 1;
        }
        Err(e) => {
            secondary.push(EffectError::from_io(
                "collapse_restore_dir_permissions",
                rel,
                &e,
            ));
        }
    }
    if let Err(err) = injected {
        secondary.push(err);
    }
}

/// Bottom-up target subtree removal driven by the exact same `Walker` (`Sides::TARGET_ONLY`).
///
/// Credits each interior deletion and permission change incrementally into `acc` as it
/// succeeds so mid-subtree failures never lose partial progress, and restores relaxed
/// read-only permissions on surviving directories in strict postorder via `Step::Cleanup`
/// (preserving any restoration errors as secondary errors on the returned `EffectError`).
fn collapse_remove_on_walker(
    base_rel: &Path,
    target_dir: &Path,
    route_validation: RouteValidation,
    faults: &StreamFaults,
    #[cfg(feature = "phase-diagnostics")] phase_ctx: Option<diff_dirs_measure_phases::PhaseContext>,
    acc: &mut CollapseRemoveAcc,
) -> Result<(), EffectError> {
    #[cfg(feature = "phase-diagnostics")]
    let phases = kernel::Phases::new(phase_ctx.as_ref());
    #[cfg(not(feature = "phase-diagnostics"))]
    let phases = kernel::Phases::NONE;
    let mut walker: Walker<TargetOnlyRemovalPolicy, CollapseDirState, ()> =
        Walker::bind_roots_with_config(
            TargetOnlyRemovalPolicy,
            target_dir,
            vec![LaneSpec::with_state(
                target_dir,
                CollapseDirState {
                    abs: target_dir.to_path_buf(),
                    relaxed_orig: None,
                },
                (),
            )],
            WalkerConfig {
                route_validation,
                #[cfg(feature = "phase-diagnostics")]
                phases: phase_ctx.clone(),
                ..WalkerConfig::default()
            },
        )
        .map_err(|e| EffectError::new("collapse_remove", base_rel, e.to_string()))?;

    let mut primary_err: Option<EffectError> = None;
    let mut secondary_errs: Vec<EffectError> = Vec::new();

    while let Some(step) = walker
        .next_step()
        .map_err(|e| EffectError::new("collapse_remove", base_rel, e.to_string()))?
    {
        match step {
            Step::Group(mut visit) => {
                let dir_abs = visit.lane_state(0).expect("state").abs.clone();
                let dir_rel = join_rel(base_rel, visit.relative());
                let mut group_err: Option<EffectError> = None;

                // Ensure read-only target dir is owner-writable before removing children,
                // remembering its original permissions so any surviving dir is restored on error.
                if let Ok(meta) = phases.operation(kernel::effect::OBSERVE_METADATA, || {
                    fs::symlink_metadata(&dir_abs)
                }) {
                    let orig = meta.permissions();
                    let writable = platform::writable(orig.clone(), true);
                    if !platform::same_permissions(&orig, &writable) {
                        match phases.operation(kernel::effect::EFFECT_SET_PERMISSIONS, || {
                            fs::set_permissions(&dir_abs, writable)
                        }) {
                            Ok(()) => {
                                visit.lane_state_mut(0).expect("state").relaxed_orig = Some(orig);
                                acc.progress.directory_permissions_set += 1;
                                acc.mutated = true;
                            }
                            Err(e) => {
                                group_err =
                                    Some(EffectError::from_io("collapse_relax_dir", &dir_rel, &e));
                            }
                        }
                    }
                }

                let mut leaves = Vec::new();
                let mut child_descents = Vec::new();
                if group_err.is_none()
                    && let Some(lane) = visit.lane(0)
                {
                    for idx in 0..lane.len() {
                        let entry = lane.entry(idx);
                        match entry.target_kind() {
                            Available::Present(Kind::Directory) => {
                                acc.planned += 1;
                                child_descents.push(diff_dirs_tree_compare::ChildChoice {
                                    name: entry.name.to_os_string(),
                                    sides: Sides::TARGET_ONLY,
                                    context: (),
                                    state: CollapseDirState {
                                        abs: dir_abs.join(entry.name),
                                        relaxed_orig: None,
                                    },
                                    acc: (),
                                });
                            }
                            Available::Present(kind) => {
                                acc.planned += 1;
                                leaves.push((
                                    dir_abs.join(entry.name),
                                    join_rel(base_rel, entry.rel),
                                    kind,
                                ));
                            }
                            _ => {}
                        }
                    }
                }

                if group_err.is_none() {
                    for (leaf_abs, leaf_rel, kind) in leaves {
                        if let Err(err) = faults.check_write(&leaf_rel) {
                            group_err = Some(err);
                            break;
                        }
                        if let Err(e) = remove_target_leaf(&leaf_abs, kind, None, phases) {
                            group_err =
                                Some(EffectError::from_io("collapse_remove_leaf", &leaf_rel, &e));
                            break;
                        }
                        if let Some(route) = visit.target_route(0) {
                            route.note_child_mutation();
                        }
                        if kind == Kind::Symlink {
                            acc.progress.symlinks_removed += 1;
                        } else {
                            acc.progress.files_removed += 1;
                        }
                        acc.visible_count += 1;
                        acc.mutated = true;
                    }
                }

                if let Some(err) = group_err {
                    primary_err.get_or_insert(err.clone());
                    visit.fail_lane(0, err.into_lane_error(), acc.visible_count);
                    visit.commit(CommitPlan::default());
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
            Step::Finish(mut finish) => {
                let rel = join_rel(base_rel, &finish.relative);
                let rm_res = faults.check_write(&rel).and_then(|()| {
                    phases
                        .operation(kernel::effect::EFFECT_REMOVE_DIRECTORY, || {
                            fs::remove_dir(&finish.state.abs)
                        })
                        .map_err(|e| EffectError::from_io("collapse_remove_dir", &rel, &e))
                });
                match rm_res {
                    Ok(()) => {
                        finish.state.relaxed_orig = None;
                        acc.progress.directories_removed += 1;
                        acc.visible_count += 1;
                        acc.mutated = true;
                    }
                    Err(err) => {
                        restore_collapse_dir_permissions(
                            &mut finish.state,
                            &rel,
                            faults,
                            phases,
                            acc,
                            &mut secondary_errs,
                        );
                        primary_err.get_or_insert(err.clone());
                        finish.fail_finalization(err.into_lane_error(), acc.visible_count);
                    }
                }
            }
            Step::Cleanup(mut cleanup) => {
                let rel = join_rel(base_rel, &cleanup.relative);
                restore_collapse_dir_permissions(
                    &mut cleanup.state,
                    &rel,
                    faults,
                    phases,
                    acc,
                    &mut secondary_errs,
                );
                if primary_err.is_none() {
                    let err = if let Some(src) = &cleanup.primary_error.source {
                        EffectError::from_inspect("collapse_remove", &rel, src)
                    } else {
                        EffectError::new(
                            "collapse_remove",
                            &rel,
                            cleanup.primary_error.message.clone(),
                        )
                    };
                    primary_err = Some(err);
                }
                cleanup.finish(None, Some(acc.visible_count));
            }
        }
    }

    if let Some(mut err) = primary_err {
        for sec in secondary_errs {
            err.push_secondary(sec);
        }
        return Err(err);
    }
    if let Some(LaneOutcome::Failed { primary, .. }) = walker.lane_outcome(0) {
        let mut err = EffectError::new(
            "collapse_remove",
            join_rel(base_rel, &primary.relative),
            primary.message.clone(),
        );
        for sec in secondary_errs {
            err.push_secondary(sec);
        }
        return Err(err);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proc_status_umask_handles_octal_lines() {
        let sample = "Name:\tdiff-dirs\nUmask:\t0022\nState:\tR (running)\n";
        assert_eq!(parse_proc_status_umask(sample), Some(0o022));
        assert_eq!(parse_proc_status_umask("Umask:  0077\n"), Some(0o077));
        assert_eq!(parse_proc_status_umask("Name:\tonly\n"), None);
        #[cfg(target_os = "linux")]
        assert!(
            read_process_umask().is_some(),
            "Linux /proc/self/status should report Umask"
        );
    }

    #[cfg(unix)]
    #[test]
    fn create_dir_direct_respects_normal_restrictive_and_fallback_umask() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let mode_of = |p: &Path| fs::symlink_metadata(p).unwrap().permissions().mode() & 0o7777;

        // 1. Normal umask (0022): 0o755 & 0o022 == 0 -> ZERO chmod!
        let p_normal = dir.path().join("normal_755");
        let (did_chmod, deferred) =
            create_dir_direct(&p_normal, 0o755, Some(0o022), kernel::Phases::NONE).unwrap();
        assert!(!did_chmod, "0o755 under umask 0022 needs no chmod");
        assert!(!deferred);

        // 2. Restrictive umask (0077): 0o755 & 0o077 != 0 -> direct chmod (ZERO lstat!) yields exact 0o755!
        let p_restrictive = dir.path().join("restrictive_755");
        let (did_chmod, deferred) =
            create_dir_direct(&p_restrictive, 0o755, Some(0o077), kernel::Phases::NONE).unwrap();
        assert!(did_chmod, "0o755 under umask 0077 must chmod directly");
        assert!(!deferred);
        assert_eq!(mode_of(&p_restrictive), 0o755);

        // 3. Restrictive umask (0077) with 0o700: 0o700 & 0o077 == 0 -> ZERO chmod!
        let p_700 = dir.path().join("restrictive_700");
        let (did_chmod, deferred) =
            create_dir_direct(&p_700, 0o700, Some(0o077), kernel::Phases::NONE).unwrap();
        assert!(!did_chmod, "0o700 under umask 0077 needs no chmod");
        assert!(!deferred);
        assert_eq!(mode_of(&p_700), 0o700);

        // 4. Read-only donor dir (0o550): starts 0o700 and marks deferred finalize!
        let p_550 = dir.path().join("deferred_550");
        let (did_chmod, deferred) =
            create_dir_direct(&p_550, 0o550, Some(0o022), kernel::Phases::NONE).unwrap();
        assert!(!did_chmod);
        assert!(deferred);
        assert_eq!(mode_of(&p_550), 0o700);

        // 5. Active live umask & fallback (None) both produce exact desired modes.
        let p_live = dir.path().join("live_755");
        let (_, deferred) =
            create_dir_direct(&p_live, 0o755, read_process_umask(), kernel::Phases::NONE).unwrap();
        assert!(!deferred);
        assert_eq!(mode_of(&p_live), 0o755);

        let p_fallback = dir.path().join("fallback_750");
        let (_, deferred) =
            create_dir_direct(&p_fallback, 0o750, None, kernel::Phases::NONE).unwrap();
        assert!(!deferred);
        assert_eq!(mode_of(&p_fallback), 0o750);
    }

    #[test]
    fn record_mutation_does_not_double_count_renewed_owned_in_stages() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("old_leaf"), b"old").unwrap();

        let mut parent = StreamScope::visible_root(target.clone(), ScopeOptions::default());
        let mut expand = parent
            .open_expand_child(
                OsStr::new("old_leaf"),
                PathBuf::from("old_leaf"),
                0o755,
                Kind::File,
            )
            .unwrap();
        expand.record_mutation(Progress::default(), 1, 1);
        assert_eq!(
            expand.accounting.renewed_owned, 0,
            "unpublished ExpandStage must not credit renewed_owned into self.accounting prematurely"
        );
        expand.finalize(Some(&mut parent)).unwrap();
        assert_eq!(
            expand.accounting.renewed_owned, 1,
            "published ExpandStage must count renewed_owned exactly once"
        );
        assert_eq!(parent.accounting.renewed_owned, 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn apply_xattrs_with_policy_distinguishes_best_effort_vs_require_on_symlink() {
        use diff_dirs_tree_inspect::XattrNamespace;
        use std::os::unix::fs::symlink;

        let base =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/scope-xattr-test");
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::tempdir_in(fs::canonicalize(&base).unwrap()).unwrap();
        let target = dir.path().join("referent.txt");
        fs::write(&target, b"ref").unwrap();
        let link = dir.path().join("sym");
        symlink(&target, &link).unwrap();

        let desired = XattrSet::new([(b"user.test".as_slice(), b"val".as_slice())]);
        let be = apply_xattrs_with_policy(
            &link,
            Path::new("sym"),
            &desired,
            XattrSyncPolicy::BestEffort(XattrNamespace::UserOnly),
            false,
        )
        .unwrap();
        assert!(
            !be,
            "BestEffort must ignore Unsupported on Linux symlink user.* xattr"
        );

        let req_err = apply_xattrs_with_policy(
            &link,
            Path::new("sym"),
            &desired,
            XattrSyncPolicy::Require(XattrNamespace::UserOnly),
            false,
        )
        .unwrap_err();
        assert_eq!(
            req_err.kind,
            super::super::policy::EffectErrorKind::Unsupported,
            "Require must fail closed with EffectErrorKind::Unsupported on Linux symlink user.* xattr"
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn publish_staged_collapse_leaf_moves_and_preserves_collider() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let stage_file = dir.path().join(".diff-dirs-leaf-stage-file");
        let dst_file = dir.path().join("published_file");
        fs::write(&stage_file, b"staged-collapse-bytes").unwrap();

        publish_staged_collapse_leaf(
            &stage_file,
            &dst_file,
            Path::new("published_file"),
            kernel::Phases::NONE,
        )
        .unwrap();
        assert!(!stage_file.exists());
        assert_eq!(fs::read(&dst_file).unwrap(), b"staged-collapse-bytes");

        // Symlink publish works identically.
        let stage_link = dir.path().join(".diff-dirs-leaf-stage-link");
        let dst_link = dir.path().join("published_link");
        symlink("target-referent", &stage_link).unwrap();
        publish_staged_collapse_leaf(
            &stage_link,
            &dst_link,
            Path::new("published_link"),
            kernel::Phases::NONE,
        )
        .unwrap();
        assert!(!stage_link.exists());
        assert_eq!(
            fs::read_link(&dst_link).unwrap(),
            Path::new("target-referent")
        );

        // Collider at `dst` MUST be preserved untouched and return EffectErrorKind::Collision.
        let stage_collider = dir.path().join(".diff-dirs-leaf-stage-collide");
        fs::write(&stage_collider, b"must-not-clobber").unwrap();
        let err = publish_staged_collapse_leaf(
            &stage_collider,
            &dst_file,
            Path::new("published_file"),
            kernel::Phases::NONE,
        )
        .unwrap_err();
        assert_eq!(err.stage, "collapse_publish_rename");
        assert_eq!(err.kind, super::super::policy::EffectErrorKind::Collision);
        assert!(
            stage_collider.exists(),
            "failed noreplace publish leaves stage slot for caller cleanup"
        );
        assert_eq!(
            fs::read(&dst_file).unwrap(),
            b"staged-collapse-bytes",
            "pre-existing collider MUST remain untouched"
        );
    }

    #[test]
    fn leaf_path_scratch_reuses_capacity_and_formats_stage_names() {
        let mut scratch = LeafPathScratch::default();
        assert_eq!(scratch.dst.capacity(), 0);
        assert_eq!(scratch.stage.capacity(), 0);
        assert_eq!(
            scratch.pid, 0,
            "pid must initialize lazily with zero syscalls when unused"
        );

        let parent = Path::new("/tmp/some/parent/payload");
        assert_eq!(
            scratch.set_dst(parent, OsStr::new("f-000")),
            parent.join("f-000")
        );
        assert_eq!(
            scratch.pid, 0,
            "non-staged dst writes must not initialize pid"
        );
        let pid = scratch.pid();
        assert_eq!(pid, std::process::id());
        assert_eq!(scratch.pid, pid);
        assert_eq!(scratch.pid(), pid);
        let dst_cap = scratch.dst.capacity();
        assert_eq!(
            scratch.set_dst(parent, OsStr::new("f-001")),
            parent.join("f-001")
        );
        assert_eq!(
            scratch.dst.capacity(),
            dst_cap,
            "equal-length sibling must reuse dst capacity"
        );

        write_stage_leaf_path(&mut scratch.stage, parent, ".diff-dirs-leaf-", 12345, 0);
        assert_eq!(scratch.stage, parent.join(".diff-dirs-leaf-12345-0"));
        let stage_cap = scratch.stage.capacity();
        write_stage_leaf_path(&mut scratch.stage, parent, ".diff-dirs-leaf-", 12345, 9);
        assert_eq!(scratch.stage, parent.join(".diff-dirs-leaf-12345-9"));
        assert_eq!(
            scratch.stage.capacity(),
            stage_cap,
            "equal-length stage name must reuse stage capacity without reallocation"
        );

        // Long prefix exceeding the 96-byte stack buffer falls back cleanly.
        let long_prefix = ".diff-dirs-leaf-".repeat(8);
        write_stage_leaf_path(&mut scratch.stage, parent, &long_prefix, 42, 7);
        assert_eq!(scratch.stage, parent.join(format!("{long_prefix}42-7")));
    }

    #[cfg(unix)]
    #[test]
    fn verify_repaired_pair_pure_metadata_privacy_verifies_without_fiemap_probes() {
        let dir = tempfile::tempdir().unwrap();
        let donor = dir.path().join("donor.bin");
        let target_private = dir.path().join("private.bin");
        let target_linked = dir.path().join("linked.bin");
        let outside = dir.path().join("outside.bin");
        let target_same = dir.path().join("same.bin");
        fs::write(&donor, b"donor-bytes-64").unwrap();
        fs::write(&target_private, b"private-bytes").unwrap();
        fs::write(&target_linked, b"linked-bytes").unwrap();
        fs::hard_link(&target_linked, &outside).unwrap();
        fs::hard_link(&donor, &target_same).unwrap();

        let plan = SharingRenewalPlan {
            privacy_repair: true,
            sharing_repair: false,
            require_private_inode: true,
            require_shared_extents: false,
            requires_reflink: false,
            verify_after_install: true,
            verify_extents: false,
        };
        let resources = ObservationResources::default();
        let mut cache = DonorSharingCache::new();
        let mut accounting = ScopeAccounting::default();

        // Private inode succeeds, returns Ok(false) (does not falsely credit extent sharing),
        // and issues ZERO FIEMAP probes.
        let verified_extents = verify_repaired_pair(
            0,
            &donor,
            &target_private,
            Path::new("private.bin"),
            plan,
            &mut cache,
            &resources,
            &mut accounting,
        )
        .unwrap();
        assert!(!verified_extents);
        assert_eq!(
            cache.stats(),
            diff_dirs_tree_inspect::DonorSharingCacheStats::default()
        );
        assert_eq!(accounting.sharing(), None);

        // LinkedTarget and SameInode fail closed at verify_privacy with sharing_verification_unmet.
        for (path, rel) in [(&target_linked, "linked.bin"), (&target_same, "same.bin")] {
            let err = verify_repaired_pair(
                0,
                &donor,
                path,
                Path::new(rel),
                plan,
                &mut cache,
                &resources,
                &mut accounting,
            )
            .unwrap_err();
            assert_eq!(err.stage, "verify_privacy");
            assert_eq!(err.kind, super::super::policy::EffectErrorKind::Refused);
        }
        let sh = accounting
            .sharing()
            .expect("unmet privacy verification recorded");
        assert_eq!(sh.repair_verification_probes, 0);
        assert_eq!(sh.sharing_repairs_verified, 0);
        assert_eq!(sh.sharing_verification_unmet, 2);
        assert_eq!(
            cache.stats(),
            diff_dirs_tree_inspect::DonorSharingCacheStats::default()
        );
    }

    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    #[test]
    fn verify_repaired_pair_warm_donor_cache_still_rejects_unshared_target() {
        use std::process::Command;

        let target_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let dir = if target_dir.is_dir() {
            tempfile::tempdir_in(&target_dir).unwrap()
        } else {
            tempfile::tempdir().unwrap()
        };
        let donor = dir.path().join("donor.bin");
        let shared = dir.path().join("shared.bin");
        let unshared = dir.path().join("unshared.bin");
        let payload: Vec<u8> = (0..(64 * 1024))
            .map(|i| ((i * 73 + 17) & 0xff) as u8)
            .collect();
        fs::write(&donor, &payload).unwrap();
        fs::write(&unshared, &payload).unwrap();
        let Ok(status) = Command::new("cp")
            .arg("--reflink=always")
            .arg(&donor)
            .arg(&shared)
            .status()
        else {
            return;
        };
        if !status.success() {
            return;
        }

        let resources = ObservationResources::default();
        let mut cache = DonorSharingCache::new();
        let plan = SharingRenewalPlan {
            privacy_repair: false,
            sharing_repair: true,
            require_private_inode: true,
            require_shared_extents: true,
            requires_reflink: true,
            verify_after_install: true,
            verify_extents: true,
        };
        let mut accounting = ScopeAccounting::default();

        // 1. Warm the donor cache via a valid reflinked peer.
        let ok = match verify_repaired_pair(
            0,
            &donor,
            &shared,
            Path::new("shared.bin"),
            plan,
            &mut cache,
            &resources,
            &mut accounting,
        ) {
            Ok(v) => v,
            Err(_) => return, // Non-Btrfs reflink filesystem (e.g. XFS).
        };
        assert!(ok);
        assert_eq!(cache.stats().donor_fiemap_probes, 1);
        assert_eq!(cache.stats().donor_run_reuses, 0);
        assert_eq!(cache.stats().target_fiemap_probes, 1);

        // 2. Warm donor cache against an unshared copy MUST still probe target fresh and reject!
        let err = verify_repaired_pair(
            0,
            &donor,
            &unshared,
            Path::new("unshared.bin"),
            plan,
            &mut cache,
            &resources,
            &mut accounting,
        )
        .unwrap_err();
        assert_eq!(err.stage, "verify_sharing");
        assert_eq!(err.kind, super::super::policy::EffectErrorKind::Refused);
        let sh = accounting.sharing().expect("sharing accounting");
        assert_eq!(sh.repair_verification_probes, 2);
        assert_eq!(sh.sharing_verification_unmet, 1);
        assert_eq!(
            cache.stats(),
            diff_dirs_tree_inspect::DonorSharingCacheStats {
                donor_fiemap_probes: 1,
                donor_run_reuses: 1,
                target_fiemap_probes: 2,
            }
        );
    }

    #[test]
    fn create_exclusive_stage_dir_never_allocates_final_basename_even_with_empty_avoid_list() {
        use std::sync::atomic::Ordering;

        let target_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let dir = if target_dir.is_dir() {
            tempfile::tempdir_in(&target_dir).unwrap()
        } else {
            tempfile::tempdir().unwrap()
        };
        let pid = std::process::id();
        let next_seq = STAGE_DIR_COUNTER.load(Ordering::Relaxed);
        let colliding_final_name = OsString::from(format!(".diff-dirs-stage-{pid}-{next_seq}"));
        let stage_path = create_exclusive_stage_dir(
            dir.path(),
            ".diff-dirs-stage-",
            Path::new(&colliding_final_name),
            Some(colliding_final_name.as_os_str()),
            &[],
            read_process_umask(),
            kernel::Phases::NONE,
        )
        .unwrap();
        assert_ne!(
            stage_path.file_name(),
            Some(colliding_final_name.as_os_str()),
            "stage allocator must never allocate the entry's own final basename"
        );
        assert!(
            !dir.path().join(&colliding_final_name).exists(),
            "final basename must remain absent on disk while staged"
        );
        assert!(stage_path.is_dir());
    }

    #[test]
    fn verify_repaired_pair_attributes_donor_vs_target_failures_with_typed_side() {
        use super::super::policy::FailureSide;

        let dir = tempfile::tempdir().unwrap();
        let existing_donor = dir.path().join("donor.bin");
        let existing_target = dir.path().join("target.bin");
        let missing_donor = dir.path().join("missing_donor.bin");
        let missing_target = dir.path().join("missing_target.bin");
        fs::write(&existing_donor, b"payload").unwrap();
        fs::write(&existing_target, b"payload").unwrap();

        let resources = ObservationResources::default();
        let mut cache = DonorSharingCache::new();

        for (verify_extents, expected_stage) in
            [(false, "verify_privacy"), (true, "verify_sharing")]
        {
            let plan = SharingRenewalPlan {
                privacy_repair: true,
                sharing_repair: verify_extents,
                require_private_inode: true,
                require_shared_extents: verify_extents,
                requires_reflink: verify_extents,
                verify_after_install: true,
                verify_extents,
            };
            let mut accounting = ScopeAccounting::default();

            let err_donor = verify_repaired_pair(
                0,
                &missing_donor,
                &existing_target,
                Path::new("item.bin"),
                plan,
                &mut cache,
                &resources,
                &mut accounting,
            )
            .unwrap_err();
            assert_eq!(err_donor.stage, expected_stage);
            assert_eq!(err_donor.side, FailureSide::Donor);

            let err_target = verify_repaired_pair(
                0,
                &existing_donor,
                &missing_target,
                Path::new("item.bin"),
                plan,
                &mut cache,
                &resources,
                &mut accounting,
            )
            .unwrap_err();
            assert_eq!(err_target.stage, expected_stage);
            assert_eq!(err_target.side, FailureSide::Target);
        }

        // On Linux with `file-comparison` as non-root, also cover chmod 0000 open failure
        // inside `probe_pair_sharing_verify_repaired` (donor vs target EACCES).
        #[cfg(all(target_os = "linux", feature = "file-comparison"))]
        if unsafe { libc::geteuid() } != 0 {
            use std::os::unix::fs::PermissionsExt;

            struct RestoreMode(PathBuf);
            impl Drop for RestoreMode {
                fn drop(&mut self) {
                    let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
                }
            }

            let plan = SharingRenewalPlan {
                privacy_repair: false,
                sharing_repair: true,
                require_private_inode: true,
                require_shared_extents: true,
                requires_reflink: true,
                verify_after_install: true,
                verify_extents: true,
            };

            {
                let _guard = RestoreMode(existing_donor.clone());
                fs::set_permissions(&existing_donor, fs::Permissions::from_mode(0o000)).unwrap();
                let mut fresh_cache = DonorSharingCache::new();
                let mut accounting = ScopeAccounting::default();
                let err = verify_repaired_pair(
                    0,
                    &existing_donor,
                    &existing_target,
                    Path::new("item.bin"),
                    plan,
                    &mut fresh_cache,
                    &resources,
                    &mut accounting,
                )
                .unwrap_err();
                assert_eq!(err.stage, "verify_sharing");
                assert_eq!(err.side, FailureSide::Donor);
                assert_eq!(err.kind.raw_os_error(), Some(libc::EACCES));
            }

            {
                let _guard = RestoreMode(existing_target.clone());
                fs::set_permissions(&existing_target, fs::Permissions::from_mode(0o000)).unwrap();
                let mut fresh_cache = DonorSharingCache::new();
                let mut accounting = ScopeAccounting::default();
                let err = verify_repaired_pair(
                    0,
                    &existing_donor,
                    &existing_target,
                    Path::new("item.bin"),
                    plan,
                    &mut fresh_cache,
                    &resources,
                    &mut accounting,
                )
                .unwrap_err();
                assert_eq!(err.stage, "verify_sharing");
                assert_eq!(err.side, FailureSide::Target);
                assert_eq!(err.kind.raw_os_error(), Some(libc::EACCES));
            }
        }
    }
}
