//! Call-local, no-follow route admission and active-ancestry route stack.
//! Routes are never serialized.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::Metadata;
use std::ops::Bound::{Included, Unbounded};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use crate::Error;
use crate::selection::native_name;

/// Policy governing how child namespace mutations (create/rename/unlink) affect
/// an already-admitted parent directory's route-kind fact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RouteValidation {
    /// Default for caller-owned stable trees: child mutations mark the parent's
    /// volatile endpoint attributes (`mtime`/permissions) stale WITHOUT
    /// invalidating the parent's route-kind admission ("every prefix up to this
    /// path is a real non-symlink directory on the bound route").
    #[default]
    ScopeStable,
    /// Opt-in strict mode: child mutations invalidate both the parent's volatile
    /// endpoint attributes AND its route-kind admission (and consequently all
    /// descendant routes anchored to it), requiring ancestor re-verification.
    RevalidateOnChildMutation,
}

fn resolve_without_collapsing_parents(path: &Path) -> Result<PathBuf, Error> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .map_err(|source| Error::Io {
                path: path.to_owned(),
                operation: "resolve inspection route",
                source,
            })
    }
}

fn verify_real_directory(path: &Path, checks: Option<&AtomicU64>) -> Result<Metadata, Error> {
    if let Some(counter) = checks {
        counter.fetch_add(1, Ordering::Relaxed);
    }
    let meta = std::fs::symlink_metadata(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        operation: "validate inspection route",
        source,
    })?;
    if meta.is_dir() {
        Ok(meta)
    } else {
        Err(Error::NotDirectory { path: path.to_owned() })
    }
}

fn verify_ancestry(path: &Path, checks: Option<&AtomicU64>) -> Result<(PathBuf, Metadata), Error> {
    let raw = resolve_without_collapsing_parents(path)?;
    let mut prefix = PathBuf::new();
    let mut last = None;
    for part in raw.components() {
        match part {
            Component::ParentDir => {
                prefix.pop();
            }
            Component::CurDir => {}
            part => prefix.push(part),
        }
        last = Some(verify_real_directory(&prefix, checks)?);
    }
    Ok((prefix, last.expect("absolute path has root component")))
}

/// Parent-linked active-ancestry route node.
///
/// Separates **route-kind admission** ("every prefix up to this path is a real
/// non-symlink directory on the bound route") from **volatile endpoint attributes**
/// (`mtime`/permissions). Entering a child verifies only the single new component
/// relative to its already-admitted parent route (1 check instead of walking all
/// ancestors). Dropping the owning frame automatically retires the route so live
/// route count stays strictly `O(depth)`.
#[derive(Debug)]
pub struct AdmittedRoute {
    parent: Option<Arc<AdmittedRoute>>,
    name: OsString,
    absolute: PathBuf,
    relative: PathBuf,
    valid: AtomicBool,
    attributes_fresh: AtomicBool,
    validation: RouteValidation,
}

impl AdmittedRoute {
    /// Admit a root directory by verifying every absolute ancestor component
    /// with no-follow semantics (refusing symlinks even immediately before `..`).
    pub fn admit_root(path: &Path, validation: RouteValidation) -> Result<Arc<Self>, Error> {
        Self::admit_root_counted(path, validation, None)
    }

    /// Admit a root directory while counting each `symlink_metadata` check.
    pub fn admit_root_counted(path: &Path, validation: RouteValidation, checks: Option<&AtomicU64>) -> Result<Arc<Self>, Error> {
        let (absolute, _) = verify_ancestry(path, checks)?;
        Ok(Arc::new(Self {
            parent: None,
            name: OsString::new(),
            absolute,
            relative: PathBuf::new(),
            valid: AtomicBool::new(true),
            attributes_fresh: AtomicBool::new(true),
            validation,
        }))
    }

    /// Admit one immediate child directory relative to this route.
    ///
    /// When `self.is_route_valid()` holds, verifies ONLY the single new child
    /// component (1 `symlink_metadata` check). If any ancestor was invalidated,
    /// re-verifies the full ancestry afresh before returning a newly admitted route.
    pub fn admit_child(self: &Arc<Self>, name: &OsStr) -> Result<Arc<Self>, Error> {
        self.admit_child_counted(name, None)
    }

    /// Admit one immediate child directory while counting `symlink_metadata` checks.
    pub fn admit_child_counted(self: &Arc<Self>, name: &OsStr, checks: Option<&AtomicU64>) -> Result<Arc<Self>, Error> {
        if !native_name(name) {
            return Err(Error::Io {
                path: self.absolute.join(name),
                operation: "validate inspection route",
                source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "expected single normal directory component"),
            });
        }
        let child_abs = self.absolute.join(name);
        let child_rel = if self.relative.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            self.relative.join(name)
        };
        if self.is_route_valid() {
            verify_real_directory(&child_abs, checks)?;
            Ok(Arc::new(Self {
                parent: Some(Arc::clone(self)),
                name: name.to_owned(),
                absolute: child_abs,
                relative: child_rel,
                valid: AtomicBool::new(true),
                attributes_fresh: AtomicBool::new(true),
                validation: self.validation,
            }))
        } else {
            let (absolute, _) = verify_ancestry(&child_abs, checks)?;
            Ok(Arc::new(Self {
                parent: None,
                name: name.to_owned(),
                absolute,
                relative: child_rel,
                valid: AtomicBool::new(true),
                attributes_fresh: AtomicBool::new(true),
                validation: self.validation,
            }))
        }
    }

    /// Re-verify full ancestry for this route, returning a freshly admitted route node.
    pub fn revalidate(&self) -> Result<Arc<Self>, Error> {
        self.revalidate_counted(None)
    }

    /// Re-verify full ancestry while counting `symlink_metadata` checks.
    pub fn revalidate_counted(&self, checks: Option<&AtomicU64>) -> Result<Arc<Self>, Error> {
        let (absolute, _) = verify_ancestry(&self.absolute, checks)?;
        Ok(Arc::new(Self {
            parent: None,
            name: self.name.clone(),
            absolute,
            relative: self.relative.clone(),
            valid: AtomicBool::new(true),
            attributes_fresh: AtomicBool::new(true),
            validation: self.validation,
        }))
    }

    /// Read fresh volatile endpoint attributes (`mtime`, permissions, etc.) on demand
    /// without conflating attribute freshness with ancestor route-kind admission.
    ///
    /// If the endpoint is no longer a real directory, invalidates this route.
    pub fn read_endpoint_attributes(&self) -> Result<Metadata, Error> {
        self.read_endpoint_attributes_counted(None)
    }

    /// Read fresh volatile endpoint attributes while counting `symlink_metadata` checks.
    pub fn read_endpoint_attributes_counted(&self, checks: Option<&AtomicU64>) -> Result<Metadata, Error> {
        match verify_real_directory(&self.absolute, checks) {
            Ok(meta) => {
                if self.is_route_valid() {
                    self.attributes_fresh.store(true, Ordering::Release);
                }
                Ok(meta)
            }
            Err(err) => {
                self.invalidate_route();
                Err(err)
            }
        }
    }

    pub fn parent(&self) -> Option<&Arc<AdmittedRoute>> {
        self.parent.as_ref()
    }

    pub fn name(&self) -> &OsStr {
        &self.name
    }

    pub fn absolute(&self) -> &Path {
        &self.absolute
    }

    pub fn relative(&self) -> &Path {
        &self.relative
    }

    pub fn validation(&self) -> RouteValidation {
        self.validation
    }

    pub fn depth(&self) -> usize {
        let mut depth = 1;
        let mut cur = self.parent.as_deref();
        while let Some(p) = cur {
            depth += 1;
            cur = p.parent.as_deref();
        }
        depth
    }

    /// Returns `true` iff this route AND every active ancestor in its parent chain
    /// still hold valid route-kind admission.
    ///
    /// A child can never retain valid ancestry through an invalidated parent.
    pub fn is_route_valid(&self) -> bool {
        let mut cur = Some(self);
        while let Some(node) = cur {
            if !node.valid.load(Ordering::Acquire) {
                return false;
            }
            cur = node.parent.as_deref();
        }
        true
    }

    /// Returns `true` iff both route-kind admission and volatile endpoint attributes
    /// are currently fresh.
    pub fn are_attributes_fresh(&self) -> bool {
        self.is_route_valid() && self.attributes_fresh.load(Ordering::Acquire)
    }

    /// Invalidate route-kind admission for this directory and (by parent-chain
    /// lookup) every active descendant anchored to it.
    pub fn invalidate_route(&self) {
        self.valid.store(false, Ordering::Release);
        self.attributes_fresh.store(false, Ordering::Release);
    }

    /// Mark volatile endpoint attributes (`mtime`/permissions) stale WITHOUT
    /// invalidating route-kind admission.
    pub fn invalidate_attributes(&self) {
        self.attributes_fresh.store(false, Ordering::Release);
    }

    /// Record a namespace mutation (create/rename/unlink) of an immediate child
    /// under this directory according to its [`RouteValidation`] policy.
    ///
    /// - Under [`RouteValidation::ScopeStable`]: marks volatile parent attributes
    ///   stale while preserving parent route-kind admission.
    /// - Under [`RouteValidation::RevalidateOnChildMutation`]: invalidates both
    ///   volatile attributes AND parent route-kind admission (and descendants).
    pub fn note_child_mutation(&self) {
        match self.validation {
            RouteValidation::ScopeStable => self.invalidate_attributes(),
            RouteValidation::RevalidateOnChildMutation => self.invalidate_route(),
        }
    }
}

/// Small, stateless on-demand route validator for non-DFS / random-access callers
/// and counted active-ancestry admission.
///
/// Unlike [`InspectionEpoch`], retains no global `BTreeMap` of historical routes.
#[derive(Debug, Default)]
pub struct RouteValidator {
    checks: AtomicU64,
}

impl RouteValidator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Validate every absolute ancestor of `path` afresh with no-follow semantics.
    pub fn validate_directory(&self, path: &Path) -> Result<Metadata, Error> {
        verify_ancestry(path, Some(&self.checks)).map(|(_, meta)| meta)
    }

    /// Admit a root route using this validator's check counter.
    pub fn admit_root(&self, path: &Path, validation: RouteValidation) -> Result<Arc<AdmittedRoute>, Error> {
        AdmittedRoute::admit_root_counted(path, validation, Some(&self.checks))
    }

    /// Admit a child route relative to `parent` using this validator's check counter.
    pub fn admit_child(&self, parent: &Arc<AdmittedRoute>, name: &OsStr) -> Result<Arc<AdmittedRoute>, Error> {
        parent.admit_child_counted(name, Some(&self.checks))
    }

    /// Re-verify an invalidated route using this validator's check counter.
    pub fn revalidate(&self, route: &AdmittedRoute) -> Result<Arc<AdmittedRoute>, Error> {
        route.revalidate_counted(Some(&self.checks))
    }

    /// Read volatile endpoint attributes on demand using this validator's check counter.
    pub fn read_endpoint_attributes(&self, route: &AdmittedRoute) -> Result<Metadata, Error> {
        route.read_endpoint_attributes_counted(Some(&self.checks))
    }

    /// Total `symlink_metadata` route checks performed through this validator.
    pub fn checks(&self) -> u64 {
        self.checks.load(Ordering::Relaxed)
    }
}

type Observation = Result<Arc<Metadata>, Arc<Error>>;
type Cell = Arc<OnceLock<Observation>>;

fn normalized(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            part => result.push(part),
        }
    }
    result
}

/// One externally returned call's route and attribute observations. Cache-index
/// locks are short; only a per-coordinate cell is held during acquisition. No
/// callbacks or recursive work run under either lock. Callers must invalidate
/// their successful namespace/permission changes before further admission.
pub struct InspectionEpoch {
    entries: Mutex<BTreeMap<PathBuf, Cell>>,
    checks: AtomicU64,
    #[cfg(feature = "route-experiment")]
    probe: crate::route_experiment::Probe,
    #[cfg(feature = "phase-diagnostics")]
    phases: Option<diff_dirs_measure_phases::PhaseContext>,
}
impl std::fmt::Debug for InspectionEpoch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InspectionEpoch").field("checks", &self.checks.load(Ordering::Relaxed)).finish()
    }
}
impl Default for InspectionEpoch {
    fn default() -> Self {
        Self {
            entries: Mutex::new(BTreeMap::new()),
            checks: AtomicU64::new(0),
            #[cfg(feature = "route-experiment")]
            probe: crate::route_experiment::Probe::new(),
            #[cfg(feature = "phase-diagnostics")]
            phases: None,
        }
    }
}

#[cfg(feature = "route-experiment")]
impl Drop for InspectionEpoch {
    fn drop(&mut self) {
        self.probe.finish(self.metadata_checks());
    }
}

impl InspectionEpoch {
    pub fn new() -> Self {
        Self::default()
    }

    /// An epoch whose uncached route admissions are attributed to the run's
    /// explicit diagnostic context. Cached routes never re-record.
    #[cfg(feature = "phase-diagnostics")]
    pub fn with_phases(phases: Option<&diff_dirs_measure_phases::PhaseContext>) -> Self {
        Self {
            phases: phases.cloned(),
            ..Self::default()
        }
    }

    #[cfg(feature = "phase-diagnostics")]
    pub fn phases(&self) -> Option<&diff_dirs_measure_phases::PhaseContext> {
        self.phases.as_ref()
    }

    #[cfg(feature = "route-experiment")]
    #[doc(hidden)]
    pub fn with_route_role(mut self, role: &'static str) -> Self {
        self.probe.role = role;
        self
    }

    #[cfg(feature = "route-experiment")]
    #[doc(hidden)]
    pub fn observe_effect_scope<'a>(&'a self, source: Option<&'a Path>, target: &'a Path) -> crate::route_experiment::EffectScope<'a> {
        self.probe.scope(source, target)
    }

    /// Admit every absolute ancestor, not merely the final component. Symlinks
    /// (including directory links) are refused, even immediately before `..`.
    /// Relative routes refuse; real parent components are admitted before ascent.
    #[cfg_attr(feature = "route-experiment", track_caller)]
    pub fn directory(&self, path: &Path) -> Observation {
        #[cfg(feature = "route-experiment")]
        {
            let mut prefixes = 0;
            let result = self.directory_inner(path, &mut prefixes);
            self.probe.lookup(path, std::panic::Location::caller(), prefixes);
            result
        }
        #[cfg(not(feature = "route-experiment"))]
        self.directory_inner(path)
    }

    fn directory_inner(&self, path: &Path, #[cfg(feature = "route-experiment")] prefixes: &mut u64) -> Observation {
        if !path.is_absolute() {
            return Err(Arc::new(Error::Io {
                path: path.to_owned(),
                operation: "validate inspection route",
                source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "expected absolute normal directory route"),
            }));
        }
        let mut prefix = PathBuf::new();
        let mut last = None;
        #[cfg(feature = "route-experiment")]
        let uncached = self.probe.uncached;
        for part in path.components() {
            match part {
                Component::ParentDir => {
                    prefix.pop();
                }
                Component::CurDir => {}
                part => prefix.push(part),
            }
            #[cfg(feature = "route-experiment")]
            {
                *prefixes += 1;
                if uncached {
                    last = Some(self.read_directory(&prefix)?);
                    continue;
                }
            }
            let cell = {
                let mut entries = self.entries.lock().expect("route index poisoned");
                let cell = entries.entry(prefix.clone()).or_default().clone();
                #[cfg(feature = "route-experiment")]
                self.probe.retained(entries.len());
                cell
            };
            last = Some(cell.get_or_init(|| self.read_directory(&prefix)).clone()?);
        }
        Ok(last.expect("absolute directory has root component"))
    }

    fn read_directory(&self, prefix: &Path) -> Observation {
        self.checks.fetch_add(1, Ordering::Relaxed);
        let read = || {
            std::fs::symlink_metadata(prefix).map_err(|source| Error::Io {
                path: prefix.to_owned(),
                operation: "validate inspection route",
                source,
            })
        };
        #[cfg(feature = "phase-diagnostics")]
        let read = || match self.phases.as_ref() {
            Some(phases) => phases.operation(diff_dirs_measure_phases::Class::OBSERVE_METADATA, read),
            None => read(),
        };
        read()
            .and_then(|m| {
                if m.is_dir() {
                    Ok(Arc::new(m))
                } else {
                    Err(Error::NotDirectory { path: prefix.to_owned() })
                }
            })
            .map_err(Arc::new)
    }

    /// Invalidate positive and negative route entries below a namespace change.
    /// Parent attributes change too; surviving leases keep their original modes.
    pub fn invalidate_subtree(&self, path: &Path) {
        #[cfg(feature = "route-experiment")]
        if self.probe.uncached {
            return;
        }
        let path = normalized(path);
        #[cfg(feature = "route-experiment")]
        self.probe.path_event('I', &path);
        let mut entries = self.entries.lock().expect("route index poisoned");
        if let Some(parent) = path.parent() {
            entries.remove(parent);
        }
        // Path ordering compares components: the endpoint and its descendants
        // form one contiguous range, even when the endpoint itself isn't cached.
        let subtree: Vec<_> = entries
            .range::<Path, _>((Included(path.as_path()), Unbounded))
            .map(|(key, _)| key)
            .take_while(|key| key.starts_with(&path))
            .cloned()
            .collect();
        for key in subtree {
            entries.remove(&key);
        }
    }

    pub fn invalidate_attributes(&self, path: &Path) {
        #[cfg(feature = "route-experiment")]
        if self.probe.uncached {
            return;
        }
        let path = normalized(path);
        #[cfg(feature = "route-experiment")]
        self.probe.path_event('A', &path);
        self.entries.lock().expect("route index poisoned").remove(&path);
    }

    pub fn metadata_checks(&self) -> u64 {
        self.checks.load(Ordering::Relaxed)
    }

    /// Inspect-owned acquisition reuse, never a public metadata certificate.
    /// The actual no-follow observation may replace an older attribute result;
    /// every ancestor must still have been admitted within this same epoch.
    pub(crate) fn acquired_directory(&self, path: &Path, metadata: &Metadata) -> Result<(), Arc<Error>> {
        if !metadata.is_dir() {
            return Ok(());
        }
        let absolute = std::path::absolute(path).map_err(|source| {
            Arc::new(Error::Io {
                path: path.to_owned(),
                operation: "resolve acquired route",
                source,
            })
        })?;
        if let Some(parent) = absolute.parent() {
            self.directory(parent)?;
        }
        #[cfg(feature = "route-experiment")]
        if self.probe.uncached {
            return Ok(());
        }
        let cell = Arc::new(OnceLock::new());
        let _ = cell.set(Ok(Arc::new(metadata.clone())));
        let path = normalized(&absolute);
        #[cfg(feature = "route-experiment")]
        self.probe.path_event('P', &path);
        let mut entries = self.entries.lock().expect("route index poisoned");
        entries.insert(path, cell);
        #[cfg(feature = "route-experiment")]
        self.probe.retained(entries.len());
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn absolute_ancestry_negative_entries_and_namespace_permission_invalidation() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile_root();
        std::fs::create_dir(root.join("real")).unwrap();
        symlink(root.join("real"), root.join("link")).unwrap();
        std::fs::create_dir(root.join("real/child")).unwrap();
        let epoch = InspectionEpoch::new();
        assert!(matches!(
            epoch.directory(&root.join("link/child")).unwrap_err().as_ref(),
            Error::NotDirectory { .. }
        ));
        let real = root.join("real");
        let first = epoch.directory(&real).unwrap();
        let count = epoch.metadata_checks();
        assert!(Arc::ptr_eq(&first, &epoch.directory(&real).unwrap()));
        assert_eq!(count, epoch.metadata_checks());
        let missing = real.join("missing");
        assert!(matches!(epoch.directory(&missing).unwrap_err().as_ref(),Error::Io { source,.. } if source.kind()==std::io::ErrorKind::NotFound));
        std::fs::create_dir(&missing).unwrap();
        epoch.invalidate_subtree(&missing);
        assert!(epoch.directory(&missing).is_ok());
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).unwrap();
        epoch.invalidate_attributes(&real);
        assert_eq!(epoch.directory(&real).unwrap().permissions().mode() & 0o777, 0o755);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn inspected_directory_metadata_is_reused_without_child_route_stat() {
        let root = tempfile_root();
        let child = root.join("child");
        std::fs::create_dir(&child).unwrap();
        let epoch = InspectionEpoch::new();
        epoch.directory(&root).unwrap();
        let before = epoch.metadata_checks();
        epoch.acquired_directory(&child, &std::fs::symlink_metadata(&child).unwrap()).unwrap();
        epoch.directory(&child).unwrap();
        assert_eq!(before, epoch.metadata_checks());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[cfg(feature = "route-experiment")]
    #[test]
    fn uncached_control_still_checks_every_ancestor_and_does_not_retain_acquisitions() {
        let root = tempfile_root();
        let real = root.join("real");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, root.join("link")).unwrap();
        let mut epoch = InspectionEpoch::new();
        epoch.probe.uncached = true;
        assert!(matches!(
            epoch.directory(&root.join("link/../real")).unwrap_err().as_ref(),
            Error::NotDirectory { .. }
        ));
        epoch.acquired_directory(&real, &std::fs::symlink_metadata(&real).unwrap()).unwrap();
        let before = epoch.metadata_checks();
        epoch.directory(&real).unwrap();
        epoch.directory(&real).unwrap();
        assert_eq!(epoch.metadata_checks() - before, 2 * real.components().count() as u64);
        assert!(epoch.entries.lock().unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn rename_invalidates_both_subtrees_and_parents_but_keeps_siblings() {
        let root = tempfile_root();
        let staging = root.join("staging");
        let output = root.join("output");
        let slot = staging.join("a");
        let target = output.join("a");
        let sibling = staging.join("a-sibling");
        std::fs::create_dir_all(slot.join("child")).unwrap();
        std::fs::create_dir_all(&sibling).unwrap();
        std::fs::create_dir(&output).unwrap();

        let epoch = InspectionEpoch::new();
        epoch.directory(&slot.join("child")).unwrap();
        epoch.directory(&slot.join("missing")).unwrap_err();
        epoch.directory(&target).unwrap_err();
        let kept = epoch.directory(&sibling).unwrap();
        let old_parent = epoch.directory(&staging).unwrap();
        let new_parent = epoch.directory(&output).unwrap();
        // Attribute eviction can leave descendants cached without their parent.
        epoch.invalidate_attributes(&slot);

        std::fs::rename(&slot, &target).unwrap();
        std::fs::create_dir_all(slot.join("missing")).unwrap();
        epoch.invalidate_subtree(&slot);
        epoch.invalidate_subtree(&target);

        epoch.directory(&target.join("child")).unwrap();
        epoch.directory(&slot.join("missing")).unwrap();
        epoch.directory(&slot.join("child")).unwrap_err();
        assert!(!Arc::ptr_eq(&old_parent, &epoch.directory(&staging).unwrap()));
        assert!(!Arc::ptr_eq(&new_parent, &epoch.directory(&output).unwrap()));
        assert!(Arc::ptr_eq(&kept, &epoch.directory(&sibling).unwrap()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn active_ancestry_scope_stable_vs_revalidate_on_child_mutation() {
        let root = tempfile_root();
        let parent_dir = root.join("parent");
        let child_a = parent_dir.join("a");
        let child_b = parent_dir.join("b");
        std::fs::create_dir_all(&child_a).unwrap();
        std::fs::create_dir_all(&child_b).unwrap();

        // 1. ScopeStable (default): child mutation marks parent attributes stale
        //    WITHOUT invalidating parent route-kind or descendants.
        let validator = RouteValidator::new();
        let r_root = validator.admit_root(&root, RouteValidation::ScopeStable).unwrap();
        let after_root = validator.checks();
        let r_parent = validator.admit_child(&r_root, OsStr::new("parent")).unwrap();
        assert_eq!(validator.checks() - after_root, 1, "entering child checks only 1 new component");
        let r_child_a = validator.admit_child(&r_parent, OsStr::new("a")).unwrap();
        assert_eq!(validator.checks() - after_root, 2);
        assert_eq!(r_child_a.depth(), 3);
        assert!(r_parent.is_route_valid());
        assert!(r_parent.are_attributes_fresh());
        assert!(r_child_a.is_route_valid());

        // Simulate child creation/rename/unlink under `parent`.
        std::fs::write(parent_dir.join("leaf.txt"), b"hello").unwrap();
        r_parent.note_child_mutation();
        assert!(r_parent.is_route_valid(), "ScopeStable retains parent route-kind");
        assert!(r_child_a.is_route_valid(), "descendant remains valid when parent route-kind retained");
        assert!(!r_parent.are_attributes_fresh(), "volatile endpoint attributes marked stale");

        // Admitting sibling `b` still performs ONLY 1 check!
        let before_b = validator.checks();
        let r_child_b = validator.admit_child(&r_parent, OsStr::new("b")).unwrap();
        assert_eq!(validator.checks() - before_b, 1, "ScopeStable sibling admission is still 1 check");
        assert!(r_child_b.is_route_valid());

        // Endpoint attributes can be refreshed independently on demand.
        let before_attr = validator.checks();
        let meta = validator.read_endpoint_attributes(&r_parent).unwrap();
        assert!(meta.is_dir());
        assert_eq!(validator.checks() - before_attr, 1);
        assert!(r_parent.are_attributes_fresh());

        // 2. RevalidateOnChildMutation (strict opt-in): child mutation invalidates
        //    BOTH parent attributes AND parent route-kind (propagating to descendants).
        let strict = RouteValidator::new();
        let s_root = strict.admit_root(&root, RouteValidation::RevalidateOnChildMutation).unwrap();
        let s_parent = strict.admit_child(&s_root, OsStr::new("parent")).unwrap();
        let s_child_a = strict.admit_child(&s_parent, OsStr::new("a")).unwrap();
        assert!(s_parent.is_route_valid());
        assert!(s_child_a.is_route_valid());

        std::fs::remove_file(parent_dir.join("leaf.txt")).unwrap();
        s_parent.note_child_mutation();
        assert!(!s_parent.is_route_valid(), "strict mode invalidates parent route-kind on child mutation");
        assert!(
            !s_child_a.is_route_valid(),
            "descendant cannot retain valid ancestry through invalidated parent"
        );
        assert!(!s_parent.are_attributes_fresh());

        // Admitting sibling `b` now re-verifies FULL ancestry (> 1 check).
        let before_strict_b = strict.checks();
        let s_child_b = strict.admit_child(&s_parent, OsStr::new("b")).unwrap();
        let strict_checks = strict.checks() - before_strict_b;
        assert!(
            strict_checks > 1,
            "strict mode must re-verify full ancestry after parent invalidation (got {strict_checks})"
        );
        assert!(s_child_b.is_route_valid());

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn on_demand_route_validator_refuses_symlink_ancestors_even_before_parent_dir() {
        use std::os::unix::fs::symlink;
        let root = tempfile_root();
        let real = root.join("real");
        std::fs::create_dir(&real).unwrap();
        symlink(&real, root.join("link")).unwrap();

        let validator = RouteValidator::new();
        assert!(validator.validate_directory(&real).is_ok());
        assert!(matches!(
            validator.validate_directory(&root.join("link/../real")),
            Err(Error::NotDirectory { .. })
        ));
        assert!(matches!(
            validator.admit_root(&root.join("link"), RouteValidation::ScopeStable),
            Err(Error::NotDirectory { .. })
        ));
        std::fs::remove_dir_all(root).unwrap();
    }
    fn tempfile_root() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/epoch-tests")).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        path
    }
}
