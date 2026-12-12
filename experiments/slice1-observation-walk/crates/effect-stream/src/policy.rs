use std::ffi::OsString;
use std::path::PathBuf;

use observe_walk::{
    Available, Comparison, EnrichableLane, ExtentSharing, FsBackend, FsError, Kind, Sides,
    SourceObservation,
};

/// Error raised while lowering an observed lane into executable effects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectError {
    pub stage: &'static str,
    pub relative: PathBuf,
    pub message: String,
}

impl EffectError {
    pub fn from_fs(stage: &'static str, err: FsError) -> Self {
        Self {
            stage,
            relative: err.path,
            message: err.message,
        }
    }

    pub fn new(stage: &'static str, relative: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            stage,
            relative: relative.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for EffectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} on {}: {}", self.stage, self.relative.display(), self.message)
    }
}

impl std::error::Error for EffectError {}

/// Validated, finite effect lowered from a live borrowed `ObservedLane`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryEffect<C> {
    Keep,
    CreateFile {
        source_abs: PathBuf,
        mode: u32,
    },
    UpdateFile {
        source_abs: PathBuf,
        mode: u32,
    },
    /// Explicit renewal of a `Comparison::Equal` owned leaf (e.g., non-shared extent repair)
    /// without falsifying the neutral comparison verdict.
    RenewOwned {
        source_abs: PathBuf,
        mode: u32,
        reason: &'static str,
    },
    CreateSymlink {
        link_target: PathBuf,
    },
    CreateDir {
        mode: u32,
        sides: Sides,
        child_context: C,
        private_root: bool,
    },
    CreateDirIfNeeded {
        mode: u32,
        sides: Sides,
        child_context: C,
    },
    EnterPairedDir {
        mode: Option<u32>,
        sides: Sides,
        child_context: C,
    },
    RemoveObsolete,
}

/// Prepared entry ready for immediate streaming execution inside the active `DirectoryScope`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedEntry<C> {
    pub index: usize,
    pub name: OsString,
    pub rel: PathBuf,
    pub comparison: Comparison,
    pub effect: EntryEffect<C>,
}

/// Immediately consumed prepared group for one lane (never queued across groups).
#[derive(Clone, Debug)]
pub struct PreparedGroup<C> {
    pub lane: usize,
    pub relative: PathBuf,
    pub entries: Vec<PreparedEntry<C>>,
}

/// Optional effect-lowering policy living strictly outside `observe-walk`.
///
/// Lowers a live borrowed `EnrichableLane<'_, C, B>` into validated immediate effects,
/// enriching execution-only demands (such as `literal_link` or `attributes`) on the same
/// live `AcquisitionCell`s.
pub trait EffectPolicy<C> {
    fn prepare<B: FsBackend>(
        &self,
        lane: &mut EnrichableLane<'_, C, B>,
    ) -> Result<PreparedGroup<C>, EffectError>;
}

/// Standard mirror effect policy used by Fixture 1 (A-writer + B-read-only).
#[derive(Clone, Copy, Debug, Default)]
pub struct MirrorEffectPolicy {
    pub private_absent_roots: bool,
    pub renew_unshared_equal_files: bool,
}

impl<C: Clone> EffectPolicy<C> for MirrorEffectPolicy {
    fn prepare<B: FsBackend>(
        &self,
        lane: &mut EnrichableLane<'_, C, B>,
    ) -> Result<PreparedGroup<C>, EffectError> {
        let lane_id = lane.lane();
        let relative = lane.relative().to_path_buf();
        let count = lane.len();
        let mut entries = Vec::with_capacity(count);

        for idx in 0..count {
            let (name, rel, comparison, extents, dir_sides, src_info, omitted) = {
                let entry = lane.entry(idx);
                let src_info = match entry.source {
                    SourceObservation::NotRequested => SourceInfo::NotRequested,
                    SourceObservation::Observed(None) => SourceInfo::Absent,
                    SourceObservation::Observed(Some(src)) => SourceInfo::Present {
                        kind: src.kind,
                        abs: src.abs.to_path_buf(),
                        mode: src.attributes.present().map(|m| m.mode),
                    },
                };
                (
                    entry.name.to_os_string(),
                    entry.rel.to_path_buf(),
                    entry.comparison,
                    entry.extents,
                    entry.directory_sides(),
                    src_info,
                    entry.omitted,
                )
            };
            if omitted {
                continue;
            }
            let default_descent = lane.default_descent(idx).cloned();

            let effect = match src_info {
                SourceInfo::NotRequested => {
                    // CRITICAL CONTRACT: `NotRequested` NEVER grants deletion or creation authority!
                    EntryEffect::Keep
                }
                SourceInfo::Absent => {
                    // Source explicitly observed absent; target-only entries kept by default here.
                    EntryEffect::Keep
                }
                SourceInfo::Present {
                    kind,
                    abs: source_abs,
                    mode: cached_mode,
                } => match kind {
                    Available::Present(Kind::File) => {
                        let mode = match cached_mode {
                            Some(m) => m,
                            None => lane
                                .enrich_donor_attributes(idx)
                                .map_err(|e| EffectError::from_fs("enrich_attributes", e))?
                                .map_or(0o644, |m| m.mode),
                        };
                        match comparison {
                            Comparison::SourceOnly => EntryEffect::CreateFile { source_abs, mode },
                            Comparison::Different | Comparison::TypeCollision { .. } => {
                                EntryEffect::UpdateFile { source_abs, mode }
                            }
                            Comparison::Equal => {
                                if self.renew_unshared_equal_files
                                    && extents == Available::Present(ExtentSharing::NotShared)
                                {
                                    EntryEffect::RenewOwned {
                                        source_abs,
                                        mode,
                                        reason: "extent_not_shared",
                                    }
                                } else {
                                    EntryEffect::Keep
                                }
                            }
                            _ => EntryEffect::Keep,
                        }
                    }
                    Available::Present(Kind::Symlink) => {
                        if matches!(
                            comparison,
                            Comparison::SourceOnly | Comparison::Different | Comparison::TypeCollision { .. }
                        ) {
                            // Enrich `literal_link` on the SAME live donor AcquisitionCell!
                            // If this fails, other lanes' `kind`/`attributes` stay unpoisoned.
                            let link_target = lane
                                .enrich_donor_link(idx)
                                .map_err(|e| EffectError::from_fs("enrich_literal_link", e))?;
                            EntryEffect::CreateSymlink { link_target }
                        } else {
                            EntryEffect::Keep
                        }
                    }
                    Available::Present(Kind::Directory) => {
                        let mode = match cached_mode {
                            Some(m) => m,
                            None => lane
                                .enrich_donor_attributes(idx)
                                .map_err(|e| EffectError::from_fs("enrich_attributes", e))?
                                .map_or(0o755, |m| m.mode),
                        };
                        let ctx = default_descent
                            .as_ref()
                            .map(|d| d.context.clone())
                            .unwrap_or_else(|| lane.context().clone());
                        if !dir_sides.target {
                            EntryEffect::CreateDir {
                                mode,
                                sides: dir_sides,
                                child_context: ctx,
                                private_root: self.private_absent_roots && relative.as_os_str().is_empty(),
                            }
                        } else {
                            EntryEffect::EnterPairedDir {
                                mode: Some(mode),
                                sides: dir_sides,
                                child_context: ctx,
                            }
                        }
                    }
                    _ => EntryEffect::Keep,
                },
            };

            entries.push(PreparedEntry {
                index: idx,
                name,
                rel,
                comparison,
                effect,
            });
        }

        Ok(PreparedGroup {
            lane: lane_id,
            relative,
            entries,
        })
    }
}

enum SourceInfo {
    NotRequested,
    Absent,
    Present {
        kind: Available<Kind>,
        abs: PathBuf,
        mode: Option<u32>,
    },
}
