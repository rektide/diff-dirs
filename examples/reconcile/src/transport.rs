//! Strict forward-only `PartsV7` JSON transport envelope for fresh-process continuation.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use diff_dirs_transfer_sync::{PARTS_V7_VERSION, PartsV7, Progress};
use serde::{Deserialize, Serialize};

use crate::{LaneContext, PolicyConfig, Result, validate_config};

pub const SCHEMA: &str = "diff-dirs.reconcile-example.v7";
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot<C = LaneContext> {
    pub schema: String,
    pub version: u32,
    pub policies: Vec<PolicyConfig>,
    pub parts: PartsV7<C>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Work {
    pub files_copied: u64,
    pub files_reflinked: u64,
    pub bytes_copied: u64,
    pub bytes_reflinked: u64,
    pub symlinks_created: u64,
    pub directories_created: u64,
    pub files_removed: u64,
    pub symlinks_removed: u64,
    pub directories_removed: u64,
    pub directory_permissions_set: u64,
}

impl From<&Progress> for Work {
    fn from(p: &Progress) -> Self {
        Self {
            files_copied: p.files_copied,
            files_reflinked: p.files_reflinked,
            bytes_copied: p.bytes_copied,
            bytes_reflinked: p.bytes_reflinked,
            symlinks_created: p.symlinks_created,
            directories_created: p.directories_created,
            files_removed: p.files_removed,
            symlinks_removed: p.symlinks_removed,
            directories_removed: p.directories_removed,
            directory_permissions_set: p.directory_permissions_set,
        }
    }
}

/// Ensure cursor publication path lies strictly outside the source and every target root.
pub fn publication_path(
    cursor: &Path,
    source_root: &Path,
    target_roots: &[PathBuf],
) -> Result<PathBuf> {
    let parent = cursor
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canon_parent = std::fs::canonicalize(parent)?;
    let file_name = cursor.file_name().ok_or("cursor path must name a file")?;
    let resolved = canon_parent.join(file_name);

    let check_outside = |root: &Path| -> Result<()> {
        let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| {
            if root.is_absolute() {
                root.to_path_buf()
            } else {
                std::env::current_dir()
                    .map(|cwd| cwd.join(root))
                    .unwrap_or_else(|_| root.to_path_buf())
            }
        });
        if resolved.starts_with(&canon_root) || canon_root.starts_with(&resolved) {
            return Err("cursor file must not reside inside a synchronized root".into());
        }
        Ok(())
    };
    check_outside(source_root)?;
    for target in target_roots {
        check_outside(target)?;
    }
    Ok(resolved)
}

pub fn write<C: Serialize + Clone + Eq>(
    cursor: &Path,
    parts: &PartsV7<C>,
    policies: Vec<PolicyConfig>,
) -> Result<()> {
    validate_config(parts, &policies)?;
    let envelope = Snapshot {
        schema: SCHEMA.to_owned(),
        version: PARTS_V7_VERSION,
        policies,
        parts: parts.clone(),
    };
    let encoded = serde_json::to_vec(&envelope)?;
    if encoded.len() as u64 > MAX_BYTES {
        return Err("cursor file exceeds maximum transport size".into());
    }
    let parent = cursor.parent().ok_or("cursor path has no parent")?;
    let mut temp = tempfile::Builder::new()
        .prefix(".reconcile-cursor-")
        .tempfile_in(parent)?;
    temp.write_all(&encoded)?;
    temp.as_file_mut().flush()?;
    temp.persist(cursor).map_err(|e| e.error)?;
    Ok(())
}

pub fn read(cursor: &Path) -> Result<(PartsV7<LaneContext>, Vec<PolicyConfig>)> {
    let file = File::open(cursor)?;
    let mut limited = file.take(MAX_BYTES + 1);
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("cursor file exceeds maximum transport size".into());
    }
    let snapshot: Snapshot<LaneContext> = serde_json::from_slice(&bytes)?;
    if snapshot.schema != SCHEMA {
        return Err(format!("unsupported cursor schema {:?}", snapshot.schema).into());
    }
    if snapshot.version != PARTS_V7_VERSION {
        return Err(format!(
            "unsupported cursor version {} (expected {})",
            snapshot.version, PARTS_V7_VERSION
        )
        .into());
    }
    validate_config(&snapshot.parts, &snapshot.policies)?;
    Ok((snapshot.parts, snapshot.policies))
}
