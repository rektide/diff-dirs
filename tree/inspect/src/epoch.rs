//! Call-local, no-follow active-ancestry route stack and on-demand route validator.
//! Routes are never serialized.

use std::ffi::{OsStr, OsString};
use std::fs::Metadata;
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc,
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
        Err(Error::NotDirectory {
            path: path.to_owned(),
        })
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
    pub fn admit_root_counted(
        path: &Path,
        validation: RouteValidation,
        checks: Option<&AtomicU64>,
    ) -> Result<Arc<Self>, Error> {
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
    pub fn admit_child_counted(
        self: &Arc<Self>,
        name: &OsStr,
        checks: Option<&AtomicU64>,
    ) -> Result<Arc<Self>, Error> {
        if !native_name(name) {
            return Err(Error::Io {
                path: self.absolute.join(name),
                operation: "validate inspection route",
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "expected single normal directory component",
                ),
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
    pub fn read_endpoint_attributes_counted(
        &self,
        checks: Option<&AtomicU64>,
    ) -> Result<Metadata, Error> {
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
    pub fn note_child_mutation(&self) {
        match self.validation {
            RouteValidation::ScopeStable => self.invalidate_attributes(),
            RouteValidation::RevalidateOnChildMutation => self.invalidate_route(),
        }
    }
}

/// Small, stateless on-demand route validator for non-DFS / random-access callers
/// and counted active-ancestry admission.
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
    pub fn admit_root(
        &self,
        path: &Path,
        validation: RouteValidation,
    ) -> Result<Arc<AdmittedRoute>, Error> {
        AdmittedRoute::admit_root_counted(path, validation, Some(&self.checks))
    }

    /// Admit a child route relative to `parent` using this validator's check counter.
    pub fn admit_child(
        &self,
        parent: &Arc<AdmittedRoute>,
        name: &OsStr,
    ) -> Result<Arc<AdmittedRoute>, Error> {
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn active_ancestry_scope_stable_vs_revalidate_on_child_mutation() {
        let root = tempfile_root();
        let parent_dir = root.join("parent");
        let child_a = parent_dir.join("a");
        let child_b = parent_dir.join("b");
        std::fs::create_dir_all(&child_a).unwrap();
        std::fs::create_dir_all(&child_b).unwrap();

        let validator = RouteValidator::new();
        let r_root = validator
            .admit_root(&root, RouteValidation::ScopeStable)
            .unwrap();
        let after_root = validator.checks();
        let r_parent = validator
            .admit_child(&r_root, OsStr::new("parent"))
            .unwrap();
        assert_eq!(validator.checks() - after_root, 1);
        let r_child_a = validator.admit_child(&r_parent, OsStr::new("a")).unwrap();
        assert_eq!(validator.checks() - after_root, 2);
        assert_eq!(r_child_a.depth(), 3);
        assert!(r_parent.is_route_valid());
        assert!(r_parent.are_attributes_fresh());
        assert!(r_child_a.is_route_valid());

        std::fs::write(parent_dir.join("leaf.txt"), b"hello").unwrap();
        r_parent.note_child_mutation();
        assert!(r_parent.is_route_valid());
        assert!(r_child_a.is_route_valid());
        assert!(!r_parent.are_attributes_fresh());

        let before_b = validator.checks();
        let r_child_b = validator.admit_child(&r_parent, OsStr::new("b")).unwrap();
        assert_eq!(validator.checks() - before_b, 1);
        assert!(r_child_b.is_route_valid());

        let before_attr = validator.checks();
        let meta = validator.read_endpoint_attributes(&r_parent).unwrap();
        assert!(meta.is_dir());
        assert_eq!(validator.checks() - before_attr, 1);
        assert!(r_parent.are_attributes_fresh());

        let strict = RouteValidator::new();
        let s_root = strict
            .admit_root(&root, RouteValidation::RevalidateOnChildMutation)
            .unwrap();
        let s_parent = strict.admit_child(&s_root, OsStr::new("parent")).unwrap();
        let s_child_a = strict.admit_child(&s_parent, OsStr::new("a")).unwrap();
        assert!(s_parent.is_route_valid());
        assert!(s_child_a.is_route_valid());

        std::fs::remove_file(parent_dir.join("leaf.txt")).unwrap();
        s_parent.note_child_mutation();
        assert!(!s_parent.is_route_valid());
        assert!(!s_child_a.is_route_valid());
        assert!(!s_parent.are_attributes_fresh());

        let before_strict_b = strict.checks();
        let s_child_b = strict.admit_child(&s_parent, OsStr::new("b")).unwrap();
        assert!(strict.checks() - before_strict_b > 1);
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
        let root = std::path::absolute(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/epoch-tests"),
        )
        .unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }
}
