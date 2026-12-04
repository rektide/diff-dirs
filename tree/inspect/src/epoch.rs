//! Call-local, no-follow route admission. This is never serialized.

use std::collections::BTreeMap;
use std::fs::Metadata;
use std::ops::Bound::{Included, Unbounded};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};

use crate::Error;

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
        let mut epoch = Self::default();
        epoch.phases = phases.cloned();
        epoch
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
    fn tempfile_root() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/epoch-tests")).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        path
    }
}
