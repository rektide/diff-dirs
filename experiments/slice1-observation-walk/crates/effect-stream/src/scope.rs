use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use observe_walk::{LaneError, Sides};

use crate::policy::{EffectError, EntryEffect, PreparedEntry};

/// Deterministic fault injection hooks for writer & cleanup witnesses.
#[derive(Clone, Debug, Default)]
pub struct WriterFaults {
    inner: Arc<Mutex<WriterFaultState>>,
}

#[derive(Debug, Default)]
struct WriterFaultState {
    fail_write: BTreeMap<PathBuf, String>,
    fail_finalize: BTreeMap<PathBuf, String>,
    fail_cleanup: BTreeMap<PathBuf, String>,
}

impl WriterFaults {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn inject_write_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.inner
            .lock()
            .expect("lock")
            .fail_write
            .insert(rel.into(), msg.into());
    }

    pub fn inject_finalize_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.inner
            .lock()
            .expect("lock")
            .fail_finalize
            .insert(rel.into(), msg.into());
    }

    pub fn inject_cleanup_error(&self, rel: impl Into<PathBuf>, msg: impl Into<String>) {
        self.inner
            .lock()
            .expect("lock")
            .fail_cleanup
            .insert(rel.into(), msg.into());
    }

    fn check_write(&self, rel: &Path) -> Result<(), EffectError> {
        if let Some(msg) = self.inner.lock().expect("lock").fail_write.get(rel).cloned() {
            return Err(EffectError::new("write", rel, msg));
        }
        Ok(())
    }

    fn check_finalize(&self, rel: &Path) -> Result<(), EffectError> {
        if let Some(msg) = self.inner.lock().expect("lock").fail_finalize.get(rel).cloned() {
            return Err(EffectError::new("finalize", rel, msg));
        }
        Ok(())
    }

    fn check_cleanup(&self, rel: &Path) -> Result<(), EffectError> {
        if let Some(msg) = self.inner.lock().expect("lock").fail_cleanup.get(rel).cloned() {
            return Err(EffectError::new("cleanup", rel, msg));
        }
        Ok(())
    }
}

/// Shared lazy-ancestor node implementing streaming `CreateIfNeeded` without a second walker.
#[derive(Debug)]
pub struct LazyAncestor {
    pub parent: Option<Arc<Mutex<LazyAncestor>>>,
    pub physical_path: PathBuf,
    pub desired_mode: u32,
    pub materialized: bool,
    pub inside_private: bool,
}

impl LazyAncestor {
    pub fn new(
        parent: Option<Arc<Mutex<LazyAncestor>>>,
        physical_path: PathBuf,
        desired_mode: u32,
        inside_private: bool,
    ) -> Arc<Mutex<Self>> {
        Arc::new(Mutex::new(Self {
            parent,
            physical_path,
            desired_mode,
            materialized: false,
            inside_private,
        }))
    }

    /// Materialize this ancestor and all unmaterialized parents top-down on the first real
    /// child effect. Returns the number of newly created **visible** directories.
    pub fn ensure_materialized(node: &Arc<Mutex<Self>>) -> Result<usize, EffectError> {
        let parent = {
            let guard = node.lock().expect("lock");
            if guard.materialized {
                return Ok(0);
            }
            guard.parent.clone()
        };
        let mut visible = 0;
        if let Some(p) = parent {
            visible += Self::ensure_materialized(&p)?;
        }
        let mut guard = node.lock().expect("lock");
        if !guard.materialized {
            // Create owner-writable (`0o700`) while populating; exact mode is finalized on `Finish`.
            fs::create_dir(&guard.physical_path)
                .map_err(|e| EffectError::new("mkdir(lazy)", &guard.physical_path, e.to_string()))?;
            fs::set_permissions(&guard.physical_path, fs::Permissions::from_mode(0o700))
                .map_err(|e| EffectError::new("chmod(lazy)", &guard.physical_path, e.to_string()))?;
            guard.materialized = true;
            if !guard.inside_private {
                visible += 1;
            }
        }
        Ok(visible)
    }

    pub fn is_materialized(node: &Arc<Mutex<Self>>) -> bool {
        node.lock().expect("lock").materialized
    }
}

/// Metadata for a root directory constructed privately and published atomically on `Step::Finish`.
#[derive(Clone, Debug)]
pub struct PrivateStage {
    pub stage_path: PathBuf,
    pub final_path: PathBuf,
    pub staged_items: usize,
}

/// Streaming writer scope owned by a walker frame (`FrameState`).
#[derive(Clone, Debug)]
pub struct DirectoryScope {
    pub relative: PathBuf,
    pub physical_path: PathBuf,
    pub final_path: PathBuf,
    pub desired_mode: Option<u32>,
    pub inside_private: bool,
    pub private_stage: Option<PrivateStage>,
    pub lazy_node: Option<Arc<Mutex<LazyAncestor>>>,
    /// Number of visible mutations completed inside this scope (0 for unpublished private stages!).
    pub visible_completed: usize,
    /// Number of `RenewOwned` operations performed inside this scope.
    pub renewed_owned: usize,
    pub finalized: bool,
    pub cleaned_up: bool,
}

impl DirectoryScope {
    pub fn root(target_root: PathBuf) -> Self {
        Self {
            relative: PathBuf::new(),
            physical_path: target_root.clone(),
            final_path: target_root,
            desired_mode: None,
            inside_private: false,
            private_stage: None,
            lazy_node: None,
            visible_completed: 0,
            renewed_owned: 0,
            finalized: false,
            cleaned_up: false,
        }
    }

    pub fn paired_child(&self, name: &Path, rel: PathBuf, desired_mode: Option<u32>) -> Self {
        let physical_path = self.physical_path.join(name);
        let final_path = self.final_path.join(name);
        Self {
            relative: rel,
            physical_path,
            final_path,
            desired_mode,
            inside_private: self.inside_private,
            private_stage: None,
            lazy_node: None,
            visible_completed: 0,
            renewed_owned: 0,
            finalized: false,
            cleaned_up: false,
        }
    }

    /// Open a newly created child directory scope (either visible or private-staged root).
    pub fn open_created_child(
        &mut self,
        name: &Path,
        rel: PathBuf,
        desired_mode: u32,
        private_root: bool,
        faults: &WriterFaults,
    ) -> Result<Self, EffectError> {
        faults.check_write(&rel)?;
        self.ensure_materialized()?;

        let final_path = self.final_path.join(name);
        if private_root && !self.inside_private {
            let stage_name = format!(".diff-dirs-stage-{}", name.to_string_lossy());
            let stage_path = self.physical_path.join(stage_name);
            fs::create_dir(&stage_path)
                .map_err(|e| EffectError::new("mkdir(private_stage)", &stage_path, e.to_string()))?;
            fs::set_permissions(&stage_path, fs::Permissions::from_mode(0o700))
                .map_err(|e| EffectError::new("chmod(private_stage)", &stage_path, e.to_string()))?;
            Ok(Self {
                relative: rel,
                physical_path: stage_path.clone(),
                final_path: final_path.clone(),
                desired_mode: Some(desired_mode),
                inside_private: true,
                private_stage: Some(PrivateStage {
                    stage_path,
                    final_path,
                    staged_items: 1,
                }),
                lazy_node: None,
                visible_completed: 0,
                renewed_owned: 0,
                finalized: false,
                cleaned_up: false,
            })
        } else {
            let physical_path = self.physical_path.join(name);
            fs::create_dir(&physical_path)
                .map_err(|e| EffectError::new("mkdir", &physical_path, e.to_string()))?;
            // Keep owner-writable (`0o700`) while populating children; finalize exact mode
            // (including `0o550` / `0o710`) on `Step::Finish`.
            fs::set_permissions(&physical_path, fs::Permissions::from_mode(0o700))
                .map_err(|e| EffectError::new("chmod(open)", &physical_path, e.to_string()))?;
            if !self.inside_private {
                self.visible_completed += 1;
            }
            Ok(Self {
                relative: rel,
                physical_path,
                final_path,
                desired_mode: Some(desired_mode),
                inside_private: self.inside_private,
                private_stage: None,
                lazy_node: None,
                visible_completed: 0,
                renewed_owned: 0,
                finalized: false,
                cleaned_up: false,
            })
        }
    }

    /// Open a lazy `CreateIfNeeded` child scope without touching the filesystem yet.
    pub fn open_conditional_child(&self, name: &Path, rel: PathBuf, desired_mode: u32) -> Self {
        let physical_path = self.physical_path.join(name);
        let final_path = self.final_path.join(name);
        let lazy_node = LazyAncestor::new(
            self.lazy_node.clone(),
            physical_path.clone(),
            desired_mode,
            self.inside_private,
        );
        Self {
            relative: rel,
            physical_path,
            final_path,
            desired_mode: Some(desired_mode),
            inside_private: self.inside_private,
            private_stage: None,
            lazy_node: Some(lazy_node),
            visible_completed: 0,
            renewed_owned: 0,
            finalized: false,
            cleaned_up: false,
        }
    }

    pub fn ensure_materialized(&mut self) -> Result<(), EffectError> {
        if let Some(node) = &self.lazy_node {
            let created_visible = LazyAncestor::ensure_materialized(node)?;
            self.visible_completed += created_visible;
        }
        Ok(())
    }

    /// Apply a single prepared leaf effect immediately inside this open scope.
    pub fn apply_leaf<C>(
        &mut self,
        entry: &PreparedEntry<C>,
        faults: &WriterFaults,
    ) -> Result<(), EffectError> {
        match &entry.effect {
            EntryEffect::Keep => Ok(()),
            EntryEffect::CreateFile { source_abs, mode } => {
                faults.check_write(&entry.rel)?;
                self.ensure_materialized()?;
                let dst = self.physical_path.join(&entry.name);
                fs::copy(source_abs, &dst)
                    .map_err(|e| EffectError::new("copy_file", &dst, e.to_string()))?;
                fs::set_permissions(&dst, fs::Permissions::from_mode(*mode))
                    .map_err(|e| EffectError::new("chmod(file)", &dst, e.to_string()))?;
                self.record_leaf_effect();
                Ok(())
            }
            EntryEffect::UpdateFile { source_abs, mode } => {
                faults.check_write(&entry.rel)?;
                self.ensure_materialized()?;
                let dst = self.physical_path.join(&entry.name);
                if dst.exists() {
                    let _ = fs::remove_file(&dst);
                }
                fs::copy(source_abs, &dst)
                    .map_err(|e| EffectError::new("update_file", &dst, e.to_string()))?;
                fs::set_permissions(&dst, fs::Permissions::from_mode(*mode))
                    .map_err(|e| EffectError::new("chmod(file)", &dst, e.to_string()))?;
                self.record_leaf_effect();
                Ok(())
            }
            EntryEffect::RenewOwned { source_abs, mode, .. } => {
                faults.check_write(&entry.rel)?;
                self.ensure_materialized()?;
                let dst = self.physical_path.join(&entry.name);
                // Stage-and-replace renewal preserving identical content/mode.
                let tmp = self
                    .physical_path
                    .join(format!(".renew-{}", entry.name.to_string_lossy()));
                fs::copy(source_abs, &tmp)
                    .map_err(|e| EffectError::new("renew_copy", &tmp, e.to_string()))?;
                fs::set_permissions(&tmp, fs::Permissions::from_mode(*mode))
                    .map_err(|e| EffectError::new("renew_chmod", &tmp, e.to_string()))?;
                fs::rename(&tmp, &dst)
                    .map_err(|e| EffectError::new("renew_rename", &dst, e.to_string()))?;
                self.renewed_owned += 1;
                self.record_leaf_effect();
                Ok(())
            }
            EntryEffect::CreateSymlink { link_target } => {
                faults.check_write(&entry.rel)?;
                self.ensure_materialized()?;
                let dst = self.physical_path.join(&entry.name);
                symlink(link_target, &dst)
                    .map_err(|e| EffectError::new("symlink", &dst, e.to_string()))?;
                self.record_leaf_effect();
                Ok(())
            }
            EntryEffect::RemoveObsolete => {
                faults.check_write(&entry.rel)?;
                let dst = self.physical_path.join(&entry.name);
                fs::remove_file(&dst)
                    .map_err(|e| EffectError::new("unlink", &dst, e.to_string()))?;
                self.record_leaf_effect();
                Ok(())
            }
            EntryEffect::CreateDir { .. }
            | EntryEffect::CreateDirIfNeeded { .. }
            | EntryEffect::EnterPairedDir { .. } => Ok(()),
        }
    }

    fn record_leaf_effect(&mut self) {
        if let Some(stage) = &mut self.private_stage {
            stage.staged_items += 1;
        } else if !self.inside_private {
            self.visible_completed += 1;
        }
    }

    /// Postorder finalization invoked ONLY on `Step::Finish`.
    /// Finalizes exact POSIX mode (including `0550` / `0710`) and publishes a private stage
    /// atomically once. Returns visible completed credit earned by this scope.
    pub fn finalize(&mut self, faults: &WriterFaults) -> Result<usize, EffectError> {
        faults.check_finalize(&self.relative)?;

        // Unmaterialized `CreateIfNeeded` directories were never created and need no chmod.
        if let Some(node) = &self.lazy_node
            && !LazyAncestor::is_materialized(node)
        {
            self.finalized = true;
            return Ok(self.visible_completed);
        }

        if let Some(mode) = self.desired_mode {
            fs::set_permissions(&self.physical_path, fs::Permissions::from_mode(mode))
                .map_err(|e| EffectError::new("chmod(finalize)", &self.physical_path, e.to_string()))?;
        }

        if let Some(stage) = &self.private_stage {
            // Publish private root once. Note: in production Linux Slice 4 this uses
            // `renameat2(RENAME_NOREPLACE)`; here in pure-std Slice 1 we reject any
            // existing target before rename to verify publication accounting semantics.
            if stage.final_path.exists() {
                return Err(EffectError::new(
                    "publish(noreplace)",
                    &stage.final_path,
                    "destination already exists",
                ));
            }
            fs::rename(&stage.stage_path, &stage.final_path)
                .map_err(|e| EffectError::new("publish(rename)", &stage.final_path, e.to_string()))?;
            self.visible_completed += stage.staged_items;
        }

        self.finalized = true;
        Ok(self.visible_completed)
    }

    /// Mandatory postorder cleanup invoked ONLY on `Step::Cleanup` when a lane has failed.
    /// Restores permissions and deletes any unpublished private stage (even containing `0550`
    /// interior directories), returning any secondary cleanup error instead of swallowing it.
    pub fn cleanup_on_failure(&mut self, faults: &WriterFaults) -> Result<(), LaneError> {
        self.cleaned_up = true;

        if let Err(e) = faults.check_cleanup(&self.relative) {
            // Still try best-effort physical cleanup of private stage before returning secondary error!
            if let Some(stage) = &self.private_stage {
                let _ = make_tree_writable_and_remove(&stage.stage_path);
            }
            return Err(LaneError::new("cleanup", &self.relative, e.message));
        }

        if let Some(stage) = &self.private_stage {
            if stage.stage_path.exists() {
                make_tree_writable_and_remove(&stage.stage_path)
                    .map_err(|e| LaneError::new("cleanup(remove_private)", &self.relative, e.to_string()))?;
            }
            // Unpublished private stage NEVER credits visible work.
            self.visible_completed = 0;
        } else if !self.inside_private {
            // Visible scope: if it was materialized and had a target mode, restore mode if
            // it exists so we don't leave a half-restricted dir behind on failure.
            if let Some(node) = &self.lazy_node
                && !LazyAncestor::is_materialized(node)
            {
                return Ok(());
            }
            if let Some(mode) = self.desired_mode
                && self.physical_path.exists()
            {
                let _ = fs::set_permissions(&self.physical_path, fs::Permissions::from_mode(mode));
            }
        }
        Ok(())
    }
}

fn make_tree_writable_and_remove(root: &Path) -> std::io::Result<()> {
    if !root.exists() {
        return Ok(());
    }
    let meta = fs::symlink_metadata(root)?;
    if meta.is_dir() {
        // Ensure `0550` / read-only directories inside the private stage become removable.
        let _ = fs::set_permissions(root, fs::Permissions::from_mode(0o700));
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            make_tree_writable_and_remove(&entry.path())?;
        }
        fs::remove_dir(root)?;
    } else {
        fs::remove_file(root)?;
    }
    Ok(())
}

/// Polymorphic per-lane frame state stored directly inside the walker's DFS stack
/// (Design Fork 2: lets mixed writer + read-only assessor lanes share ONE walker cleanly).
#[derive(Clone, Debug)]
pub enum LaneFrame {
    ReadOnly,
    Writer(DirectoryScope),
}

impl LaneFrame {
    pub fn as_writer_mut(&mut self) -> Option<&mut DirectoryScope> {
        match self {
            Self::Writer(s) => Some(s),
            Self::ReadOnly => None,
        }
    }

    pub fn is_writer(&self) -> bool {
        matches!(self, Self::Writer(_))
    }
}

/// Helper for opening child `LaneFrame`s from prepared directory effects.
pub fn open_child_frame<C>(
    parent: &mut DirectoryScope,
    entry: &PreparedEntry<C>,
    faults: &WriterFaults,
) -> Result<Option<(Sides, C, DirectoryScope)>, EffectError>
where
    C: Clone,
{
    match &entry.effect {
        EntryEffect::CreateDir {
            mode,
            sides,
            child_context,
            private_root,
        } => {
            let child = parent.open_created_child(
                Path::new(&entry.name),
                entry.rel.clone(),
                *mode,
                *private_root,
                faults,
            )?;
            Ok(Some((*sides, child_context.clone(), child)))
        }
        EntryEffect::CreateDirIfNeeded {
            mode,
            sides,
            child_context,
        } => {
            let child = parent.open_conditional_child(Path::new(&entry.name), entry.rel.clone(), *mode);
            Ok(Some((*sides, child_context.clone(), child)))
        }
        EntryEffect::EnterPairedDir {
            mode,
            sides,
            child_context,
        } => {
            let child = parent.paired_child(Path::new(&entry.name), entry.rel.clone(), *mode);
            Ok(Some((*sides, child_context.clone(), child)))
        }
        _ => Ok(None),
    }
}
