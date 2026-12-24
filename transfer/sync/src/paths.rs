use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::Failure;

pub(crate) fn exists(path: &Path) -> Result<bool, Failure> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(Failure::io("inspect", path, error)),
    }
}

/// Check each ancestor before canonicalization, including the existing prefix
/// of a missing target. No creation, probes, or source writes.
pub(crate) fn root(path: &Path, allow_missing: bool) -> Result<PathBuf, Failure> {
    root_with_leaf(path, allow_missing, false)
}

pub(crate) fn root_with_leaf(
    path: &Path,
    allow_missing: bool,
    allow_leaf: bool,
) -> Result<PathBuf, Failure> {
    let absolute =
        std::path::absolute(path).map_err(|error| Failure::io("resolve root", path, error))?;
    let mut bound = PathBuf::new();
    let mut components = absolute.components().peekable();
    while let Some(component) = components.next() {
        match component {
            Component::ParentDir => {
                bound.pop();
            }
            Component::CurDir => {}
            component => bound.push(component),
        }
        match fs::symlink_metadata(&bound) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) if allow_leaf && components.peek().is_none() => {
                // Canonicalize only the real parent, NEVER the selected leaf.
                let parent = bound.parent().expect("leaf root has parent");
                let canonical = fs::canonicalize(parent)
                    .map_err(|error| Failure::io("canonicalize root parent", parent, error))?;
                return Ok(canonical.join(bound.file_name().expect("leaf root has name")));
            }
            Ok(_) => {
                return Err(Failure::invalid(
                    "bind roots",
                    &bound,
                    "root and existing ancestors must be real directories",
                ));
            }
            Err(error) if allow_missing && error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(Failure::io("bind roots", &bound, error)),
        }
    }
    // Canonicalize the deepest existing ancestor, then reattach absent names.
    let mut existing = bound.as_path();
    let mut suffix = Vec::new();
    while !exists(existing)? {
        suffix.push(
            existing
                .file_name()
                .ok_or_else(|| Failure::invalid("bind roots", path, "no existing ancestor"))?
                .to_os_string(),
        );
        existing = existing
            .parent()
            .ok_or_else(|| Failure::invalid("bind roots", path, "no existing ancestor"))?;
    }
    let mut canonical = fs::canonicalize(existing)
        .map_err(|error| Failure::io("canonicalize root", existing, error))?;
    for name in suffix.into_iter().rev() {
        canonical.push(name);
    }
    Ok(canonical)
}
