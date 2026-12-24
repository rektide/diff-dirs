//! Opt-in, lazy pairwise Btrfs extent-sharing observation and inode-relation classification.
//!
//! `Comparison::Equal` strictly means *"satisfies the selected `ComparisonRecipe`"*.
//! Pairwise Btrfs extent sharing is a separate, on-demand relation between two bound
//! regular-file endpoints `(donor, target)`. It performs zero `FIEMAP` syscalls unless
//! explicitly probed.

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, Metadata};
use std::path::Path;
use std::sync::Arc;

use diff_dirs_tree_observe::ObservationResources;
#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
use diff_dirs_tree_observe::file::{ADDRESS_DOMAIN, BACKEND_UNAVAILABLE, Observed};
#[cfg(all(target_os = "linux", feature = "file-comparison"))]
use diff_dirs_tree_observe::file::{ObjectStamp, RegularFile};
use diff_dirs_tree_observe::layout::{LayoutBinding, LayoutRun};
#[cfg(all(target_os = "linux", feature = "file-comparison"))]
use diff_dirs_tree_observe::layout::{LayoutBindingCache, LayoutCursor, MAX_DIRECT_RUNS};

use crate::{Error, Side};

/// Failure during a paired donor/target sharing or inode-privacy probe, preserving
/// which physical side ([`Side::Original`] donor vs [`Side::Target`] target) failed.
#[derive(Clone, Debug)]
pub struct PairProbeError {
    pub side: Side,
    pub error: Arc<Error>,
}

impl PairProbeError {
    #[inline]
    pub fn new(side: Side, error: impl Into<Arc<Error>>) -> Self {
        Self {
            side,
            error: error.into(),
        }
    }

    #[inline]
    pub fn donor(error: impl Into<Arc<Error>>) -> Self {
        Self::new(Side::Original, error)
    }

    #[inline]
    pub fn target(error: impl Into<Arc<Error>>) -> Self {
        Self::new(Side::Target, error)
    }

    #[inline]
    pub const fn side(&self) -> Side {
        self.side
    }

    #[inline]
    pub fn error(&self) -> &Error {
        &self.error
    }
}

impl fmt::Display for PairProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for PairProbeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.error.as_ref())
    }
}

/// Relationship between the donor and target inodes for a paired regular file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InodeRelation {
    /// Same Btrfs `LayoutDomain`, subvolume, and inode number (hardlink alias — NOT receiver-private!).
    SameInode,
    /// Distinct `(subvolume, inode)` from donor and target `st_nlink == 1`.
    DistinctPrivateInode,
    /// Distinct `(subvolume, inode)` from donor, but target `st_nlink > 1`.
    DistinctMultiplyLinkedInode,
    /// Platform lacks metadata inode identity and link-count evidence to establish or disprove
    /// receiver inode privacy.
    Unavailable,
}

/// Conservative reason why pairwise extent sharing could neither be proven nor disproved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharingUnknownReason {
    /// Platform, feature flag, or filesystem does not support Btrfs layout / FIEMAP observation.
    BackendUnavailable,
    /// Donor and target reside in different Btrfs address domains (different mount or filesystem).
    DifferentLayoutDomain,
    /// Small inline or tail-packed extent stored inside filesystem metadata (`FIEMAP_EXTENT_DATA_INLINE` / `DATA_TAIL`).
    Inline,
    /// Compressed, encrypted, or otherwise encoded extent (`FIEMAP_EXTENT_ENCODED` / `DATA_ENCRYPTED`).
    EncodedOrCompressed,
    /// Delayed-allocation or preallocated unwritten extent (`FIEMAP_EXTENT_DELALLOC` / `UNWRITTEN`).
    DelallocOrUnwritten,
    /// Other unsupported FIEMAP extent mapping flag (e.g. `NOT_ALIGNED` without inline, `MERGED`).
    UnsupportedMapping,
    /// Concurrent file/extent shift, `FIEMAP_EXTENT_UNKNOWN`, invalid/incomplete mapping, or `MAX_PAGES` limit.
    UnresolvedMapping,
}

/// Pairwise physical extent-sharing verdict across `[0..len)` for two equal-length regular files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharingVerdict {
    /// File length is 0 bytes (vacuously requires zero physical data extents).
    VacuousEmpty,
    /// Non-empty file whose logical range `[0..len)` consists entirely of unallocated sparse holes on both sides.
    VacuousSparseHoles,
    /// Every allocated logical byte in `[0..len)` maps to the exact same physical byte address in the same `LayoutDomain` (and holes align).
    FullyShared { shared_bytes: u64 },
    /// Same `LayoutDomain` and readable mappings, but at least one logical sub-range differs in physical backing (e.g. independent copy or partial CoW write).
    NotFullyShared {
        shared_bytes: u64,
        unshared_bytes: u64,
    },
    /// Sharing could not be established or disproved by conservative FIEMAP inspection.
    Unknown(SharingUnknownReason),
}

/// Combined pairwise Btrfs extent-sharing verdict and inode-privacy relation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairSharing {
    pub verdict: SharingVerdict,
    pub inode: InodeRelation,
}

/// Returns `true` when this platform provides metadata inode identity and link-count
/// evidence (`st_dev`, `st_ino`, `st_nlink`) for receiver inode-privacy classification.
#[inline]
pub const fn inode_privacy_backend_available() -> bool {
    cfg!(unix)
}

/// Returns `true` when this build includes the platform pairwise physical extent-sharing
/// backend (Linux with `feature = "file-comparison"`).
///
/// Compile-time backend availability is a necessary precondition for pairwise extent
/// inspection; runtime probes on non-Btrfs filesystems can still yield
/// [`SharingUnknownReason::BackendUnavailable`].
#[inline]
pub const fn pair_sharing_backend_available() -> bool {
    cfg!(all(target_os = "linux", feature = "file-comparison"))
}

/// Classify the inode relation from two verified Btrfs [`LayoutBinding`]s and the target's link count.
#[inline]
pub fn classify_inode_relation(
    source: LayoutBinding,
    target: LayoutBinding,
    target_nlink: u64,
) -> InodeRelation {
    if source == target {
        InodeRelation::SameInode
    } else if target_nlink > 1 {
        InodeRelation::DistinctMultiplyLinkedInode
    } else {
        InodeRelation::DistinctPrivateInode
    }
}

/// Pure-metadata inode-relation classification from `lstat` / `symlink_metadata`,
/// independent of file length and requiring ZERO `FIEMAP` syscalls or `file-comparison` backend.
///
/// On Unix, compares `(st_dev, st_ino)` for [`InodeRelation::SameInode`] and checks
/// `target.nlink() > 1` for [`InodeRelation::DistinctMultiplyLinkedInode`]. On non-Unix
/// platforms lacking metadata inode/link-count evidence, returns [`InodeRelation::Unavailable`].
#[inline]
pub fn classify_inode_relation_metadata(source: &Metadata, target: &Metadata) -> InodeRelation {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if source.dev() == target.dev() && source.ino() == target.ino() {
            InodeRelation::SameInode
        } else if target.nlink() > 1 {
            InodeRelation::DistinctMultiplyLinkedInode
        } else {
            InodeRelation::DistinctPrivateInode
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (source, target);
        InodeRelation::Unavailable
    }
}

#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
const FIEMAP_EXTENT_DELALLOC: u32 = 0x0000_0004;
#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
const FIEMAP_EXTENT_ENCODED: u32 = 0x0000_0008;
#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
const FIEMAP_EXTENT_DATA_ENCRYPTED: u32 = 0x0000_0080;
#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
const FIEMAP_EXTENT_DATA_INLINE: u32 = 0x0000_0200;
#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
const FIEMAP_EXTENT_DATA_TAIL: u32 = 0x0000_0400;
#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
const FIEMAP_EXTENT_UNWRITTEN: u32 = 0x0000_0800;

#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
#[inline]
fn unknown_reason_from_unsupported(code: u32) -> SharingUnknownReason {
    match code {
        BACKEND_UNAVAILABLE | ADDRESS_DOMAIN => SharingUnknownReason::BackendUnavailable,
        _ => SharingUnknownReason::UnsupportedMapping,
    }
}

#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
#[inline]
fn unknown_reason_from_flags(flags: u32, fallback: SharingUnknownReason) -> SharingUnknownReason {
    if flags & (FIEMAP_EXTENT_DATA_INLINE | FIEMAP_EXTENT_DATA_TAIL) != 0 {
        SharingUnknownReason::Inline
    } else if flags & (FIEMAP_EXTENT_ENCODED | FIEMAP_EXTENT_DATA_ENCRYPTED) != 0 {
        SharingUnknownReason::EncodedOrCompressed
    } else if flags & (FIEMAP_EXTENT_DELALLOC | FIEMAP_EXTENT_UNWRITTEN) != 0 {
        SharingUnknownReason::DelallocOrUnwritten
    } else {
        fallback
    }
}

/// One step from a layout stream, carrying fine-grained [`SharingUnknownReason`] on rejection.
pub(crate) enum SharingStreamItem {
    Run(Option<LayoutRun>),
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "file-comparison"))),
        allow(dead_code)
    )]
    Unknown(SharingUnknownReason),
}

#[cfg(any(test, all(target_os = "linux", feature = "file-comparison")))]
fn cursor_next_for_sharing<E>(
    cursor: &mut diff_dirs_tree_observe::layout::LayoutCursor,
    len: u64,
    read: impl FnMut(u64, u64) -> Result<Observed<diff_dirs_tree_observe::layout::LayoutPage>, E>,
) -> Result<SharingStreamItem, E> {
    match cursor.next(len, read)? {
        Observed::Ready(run) => Ok(SharingStreamItem::Run(run)),
        Observed::Unsupported(code) => {
            let fallback = unknown_reason_from_unsupported(code);
            let reason = if fallback == SharingUnknownReason::BackendUnavailable {
                fallback
            } else {
                unknown_reason_from_flags(cursor.rejected_flags(), fallback)
            };
            Ok(SharingStreamItem::Unknown(reason))
        }
        Observed::Unresolved(_) => Ok(SharingStreamItem::Unknown(unknown_reason_from_flags(
            cursor.rejected_flags(),
            SharingUnknownReason::UnresolvedMapping,
        ))),
    }
}

#[inline]
fn valid_run_at(run: LayoutRun, pos: u64, len: u64) -> bool {
    run.length > 0
        && run.logical == pos
        && run
            .logical
            .checked_add(run.length)
            .is_some_and(|end| end <= len)
        && run
            .physical
            .is_none_or(|p| p.checked_add(run.length).is_some())
}

#[inline]
fn advance_run(run: LayoutRun, step: u64) -> Option<LayoutRun> {
    let rem = run.length - step;
    if rem == 0 {
        None
    } else {
        Some(LayoutRun {
            logical: run.logical + step,
            length: rem,
            physical: run.physical.map(|p| p + step),
        })
    }
}

/// Pure, streaming two-cursor extent comparator over normalized [`LayoutRun`] slices covering `[0..len)`.
///
/// Properly slices overlapping runs of unequal lengths so split vs. coalesced contiguous physical
/// extents verify identically as [`SharingVerdict::FullyShared`].
pub fn compare_extent_runs(
    len: u64,
    source_runs: &[LayoutRun],
    target_runs: &[LayoutRun],
) -> SharingVerdict {
    let mut src = source_runs.iter().copied();
    let mut tgt = target_runs.iter().copied();
    match compare_extent_streams::<std::convert::Infallible>(
        len,
        || Ok(SharingStreamItem::Run(src.next())),
        || Ok(SharingStreamItem::Run(tgt.next())),
    ) {
        Ok(verdict) => verdict,
        Err(infallible) => match infallible {},
    }
}

/// Combine verified Btrfs [`LayoutBinding`]s, target link count, and normalized extent runs into a [`PairSharing`].
///
/// Checks `LayoutDomain` equality before comparing physical addresses so identical physical offsets
/// across distinct mounts or filesystems always yield [`SharingUnknownReason::DifferentLayoutDomain`].
pub fn compare_bound_extent_runs(
    source: LayoutBinding,
    target: LayoutBinding,
    target_nlink: u64,
    len: u64,
    source_runs: &[LayoutRun],
    target_runs: &[LayoutRun],
) -> PairSharing {
    let inode = classify_inode_relation(source, target, target_nlink);
    if source.domain != target.domain {
        return PairSharing {
            verdict: SharingVerdict::Unknown(SharingUnknownReason::DifferentLayoutDomain),
            inode,
        };
    }
    PairSharing {
        verdict: compare_extent_runs(len, source_runs, target_runs),
        inode,
    }
}

/// Streaming two-cursor extent comparator shared by both pure slice tests and live `LayoutCursor` probes.
pub(crate) fn compare_extent_streams<E>(
    len: u64,
    mut next_source: impl FnMut() -> Result<SharingStreamItem, E>,
    mut next_target: impl FnMut() -> Result<SharingStreamItem, E>,
) -> Result<SharingVerdict, E> {
    if len == 0 {
        return Ok(SharingVerdict::VacuousEmpty);
    }

    let mut pos: u64 = 0;
    let mut src_cur: Option<LayoutRun> = None;
    let mut tgt_cur: Option<LayoutRun> = None;
    let mut shared_bytes: u64 = 0;
    let mut unshared_bytes: u64 = 0;
    let mut any_allocated = false;

    while pos < len {
        if src_cur.is_none() {
            match next_source()? {
                SharingStreamItem::Run(Some(run)) => {
                    if !valid_run_at(run, pos, len) {
                        return Ok(SharingVerdict::Unknown(
                            SharingUnknownReason::UnresolvedMapping,
                        ));
                    }
                    src_cur = Some(run);
                }
                SharingStreamItem::Run(None) => {
                    return Ok(SharingVerdict::Unknown(
                        SharingUnknownReason::UnresolvedMapping,
                    ));
                }
                SharingStreamItem::Unknown(reason) => {
                    return Ok(SharingVerdict::Unknown(reason));
                }
            }
        }
        if tgt_cur.is_none() {
            match next_target()? {
                SharingStreamItem::Run(Some(run)) => {
                    if !valid_run_at(run, pos, len) {
                        return Ok(SharingVerdict::Unknown(
                            SharingUnknownReason::UnresolvedMapping,
                        ));
                    }
                    tgt_cur = Some(run);
                }
                SharingStreamItem::Run(None) => {
                    return Ok(SharingVerdict::Unknown(
                        SharingUnknownReason::UnresolvedMapping,
                    ));
                }
                SharingStreamItem::Unknown(reason) => {
                    return Ok(SharingVerdict::Unknown(reason));
                }
            }
        }

        let s = src_cur.expect("source run loaded");
        let t = tgt_cur.expect("target run loaded");
        let step = s.length.min(t.length);

        match (s.physical, t.physical) {
            (None, None) => {}
            (Some(sp), Some(tp)) => {
                any_allocated = true;
                if sp == tp {
                    shared_bytes += step;
                } else {
                    unshared_bytes += step;
                }
            }
            (Some(_), None) | (None, Some(_)) => {
                any_allocated = true;
                unshared_bytes += step;
            }
        }

        pos += step;
        src_cur = advance_run(s, step);
        tgt_cur = advance_run(t, step);
    }

    if src_cur.is_some() || tgt_cur.is_some() {
        return Ok(SharingVerdict::Unknown(
            SharingUnknownReason::UnresolvedMapping,
        ));
    }

    match next_source()? {
        SharingStreamItem::Run(None) => {}
        SharingStreamItem::Run(Some(_)) => {
            return Ok(SharingVerdict::Unknown(
                SharingUnknownReason::UnresolvedMapping,
            ));
        }
        SharingStreamItem::Unknown(reason) => {
            return Ok(SharingVerdict::Unknown(reason));
        }
    }
    match next_target()? {
        SharingStreamItem::Run(None) => {}
        SharingStreamItem::Run(Some(_)) => {
            return Ok(SharingVerdict::Unknown(
                SharingUnknownReason::UnresolvedMapping,
            ));
        }
        SharingStreamItem::Unknown(reason) => {
            return Ok(SharingVerdict::Unknown(reason));
        }
    }

    if !any_allocated {
        Ok(SharingVerdict::VacuousSparseHoles)
    } else if unshared_bytes == 0 {
        Ok(SharingVerdict::FullyShared { shared_bytes })
    } else {
        Ok(SharingVerdict::NotFullyShared {
            shared_bytes,
            unshared_bytes,
        })
    }
}

/// Diagnostic counters for per-directory donor extent-sharing reuse.
///
/// Reusing cached `Ready` donor extent runs across peer lanes or `VerifyRepairedShared`
/// post-repair verifications operates under the stable-layout assumption: donor
/// `ObjectStamp` matching checks `dev`/`ino`/`len`/`mtime`/`ctime` rather than a
/// kernel write-generation counter. Callers requiring an uncached two-sided probe
/// should call [`probe_pair_sharing_fresh`].
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DonorSharingCacheStats {
    /// Number of donor `FIEMAP_FLAG_SYNC` run collections executed.
    pub donor_fiemap_probes: u64,
    /// Number of pairwise sharing checks (peer-lane observations or `VerifyRepairedShared`
    /// post-repair verifications) that compared a fresh target probe against the
    /// same directory group's cached `Ready` donor extent runs without re-opening
    /// or re-probing the donor (valid under the stable-layout assumption).
    pub donor_run_reuses: u64,
    /// Number of target `FIEMAP_FLAG_SYNC` stream probes executed.
    pub target_fiemap_probes: u64,
}

impl DonorSharingCacheStats {
    pub fn merge_from(&mut self, other: Self) {
        self.donor_fiemap_probes += other.donor_fiemap_probes;
        self.donor_run_reuses += other.donor_run_reuses;
        self.target_fiemap_probes += other.target_fiemap_probes;
    }
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
enum CachedDonorRuns {
    Unloaded,
    Ready(Vec<LayoutRun>),
    Unknown(SharingUnknownReason),
    TooManyRuns,
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
struct CachedDonorSharing {
    stamp: ObjectStamp,
    binding: Observed<LayoutBinding>,
    runs: CachedDonorRuns,
}

/// Per-directory donor extent-sharing cache owned by [`ObservedGroup`](crate::ObservedGroup)
/// and shared across peer lanes and post-repair verification within the same directory step.
///
/// Zero-sized (`size_of::<DonorSharingCache>() == 0`) when the Linux `file-comparison`
/// backend is not active, and zero heap allocations when empty (unused when sharing
/// observation is disabled).
#[doc(hidden)]
#[derive(Default)]
pub struct DonorSharingCache {
    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    slots: BTreeMap<usize, CachedDonorSharing>,
    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    stats: DonorSharingCacheStats,
}

impl DonorSharingCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        #[cfg(all(target_os = "linux", feature = "file-comparison"))]
        {
            self.slots.is_empty()
        }
        #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
        {
            true
        }
    }

    pub fn stats(&self) -> DonorSharingCacheStats {
        #[cfg(all(target_os = "linux", feature = "file-comparison"))]
        {
            self.stats
        }
        #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
        {
            DonorSharingCacheStats::default()
        }
    }
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
enum CollectRunsOutcome {
    Ready(Vec<LayoutRun>),
    Unknown(SharingUnknownReason),
    TransientUnresolved,
    TooManyRuns,
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
fn collect_donor_runs(file: &RegularFile, len: u64) -> Result<CollectRunsOutcome, Arc<Error>> {
    let mut runs: Vec<LayoutRun> = Vec::new();
    let mut cursor = LayoutCursor::default();
    loop {
        match cursor_next_for_sharing(&mut cursor, len, |start, end| {
            file.fiemap_page(start, end)
                .map_err(Error::from)
                .map_err(Arc::new)
        })? {
            SharingStreamItem::Run(Some(run)) => {
                if let Some(last) = runs.last_mut() {
                    let adjacent = match (last.physical, run.physical) {
                        (None, None) => true,
                        (Some(a), Some(b)) => a.checked_add(last.length) == Some(b),
                        _ => false,
                    };
                    if adjacent {
                        last.length += run.length;
                        continue;
                    }
                }
                if runs.len() == MAX_DIRECT_RUNS {
                    return Ok(CollectRunsOutcome::TooManyRuns);
                }
                runs.push(run);
            }
            SharingStreamItem::Run(None) => {
                return match file.verify().map_err(Error::from).map_err(Arc::new)? {
                    Observed::Ready(()) => Ok(CollectRunsOutcome::Ready(runs)),
                    Observed::Unsupported(c) => Ok(CollectRunsOutcome::Unknown(
                        unknown_reason_from_unsupported(c),
                    )),
                    Observed::Unresolved(_) => Ok(CollectRunsOutcome::TransientUnresolved),
                };
            }
            SharingStreamItem::Unknown(SharingUnknownReason::UnresolvedMapping) => {
                return Ok(CollectRunsOutcome::TransientUnresolved);
            }
            SharingStreamItem::Unknown(reason) => {
                return Ok(CollectRunsOutcome::Unknown(reason));
            }
        }
    }
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
pub(crate) enum LayoutCacheRef<'a> {
    Resources(&'a ObservationResources),
    Local(&'a mut LayoutBindingCache),
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
impl LayoutCacheRef<'_> {
    fn layout_binding(
        &mut self,
        file: &RegularFile,
    ) -> Result<Observed<LayoutBinding>, Arc<Error>> {
        match self {
            Self::Resources(resources) => resources
                .layout_binding(file)
                .map_err(Error::from)
                .map_err(Arc::new),
            Self::Local(cache) => file
                .layout_binding_cached(cache)
                .map_err(Error::from)
                .map_err(Arc::new),
        }
    }
}

/// Live Linux Btrfs pairwise extent-sharing probe with per-slot donor caching across peer lanes
/// and per-walk `st_dev` Btrfs identity caching via `layout_cache`.
///
/// When `refresh_non_ready_donor` is `true` (post-repair verification):
/// - Reuses the cached donor `LayoutBinding` and `Ready` extent runs directly (0 donor opens,
///   0 donor FIEMAPs) ONLY when `donor_stamp` matches, `binding` is `Observed::Ready(_)`, and
///   `len == 0` or `runs` is already `CachedDonorRuns::Ready(_)`.
/// - Otherwise (cold cache, `Unloaded`, `Unknown(_)` such as pre-`FICLONE` delalloc,
///   `TooManyRuns`, or changed donor stamp), probes the donor fresh ONCE, updates
///   `donor_cache[slot_idx]`, and shares that fresh donor map with remaining peer receivers.
/// - Always opens and `FIEMAP_FLAG_SYNC`-probes the target file completely fresh.
#[cfg(all(target_os = "linux", feature = "file-comparison"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_pair_sharing_live(
    slot_idx: usize,
    donor_path: &Path,
    donor_meta: &Metadata,
    target_path: &Path,
    target_meta: &Metadata,
    donor_cache: &mut DonorSharingCache,
    mut layout_cache: LayoutCacheRef<'_>,
    refresh_non_ready_donor: bool,
) -> Result<PairSharing, PairProbeError> {
    let len = donor_meta.len();
    let fallback_inode = classify_inode_relation_metadata(donor_meta, target_meta);
    let Some(donor_stamp) = ObjectStamp::from_metadata(donor_meta) else {
        return Ok(PairSharing {
            verdict: SharingVerdict::Unknown(SharingUnknownReason::BackendUnavailable),
            inode: fallback_inode,
        });
    };

    let target_file = match RegularFile::open(target_path, target_meta)
        .map_err(|e| PairProbeError::target(Error::from(e)))?
    {
        Observed::Ready(f) => f,
        Observed::Unsupported(c) => {
            return Ok(PairSharing {
                verdict: SharingVerdict::Unknown(unknown_reason_from_unsupported(c)),
                inode: fallback_inode,
            });
        }
        Observed::Unresolved(_) => {
            return Ok(PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping),
                inode: fallback_inode,
            });
        }
    };

    let mut open_source: Option<RegularFile> = None;
    let cache_valid = donor_cache.slots.get(&slot_idx).is_some_and(|c| {
        c.stamp == donor_stamp
            && (!refresh_non_ready_donor
                || (matches!(c.binding, Observed::Ready(_))
                    && (len == 0 || matches!(c.runs, CachedDonorRuns::Ready(_)))))
    });
    if !cache_valid {
        let sf = match RegularFile::open(donor_path, donor_meta)
            .map_err(|e| PairProbeError::donor(Error::from(e)))?
        {
            Observed::Ready(f) => f,
            Observed::Unsupported(c) => {
                return Ok(PairSharing {
                    verdict: SharingVerdict::Unknown(unknown_reason_from_unsupported(c)),
                    inode: fallback_inode,
                });
            }
            Observed::Unresolved(_) => {
                return Ok(PairSharing {
                    verdict: SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping),
                    inode: fallback_inode,
                });
            }
        };
        let sb = layout_cache
            .layout_binding(&sf)
            .map_err(PairProbeError::donor)?;
        donor_cache.slots.insert(
            slot_idx,
            CachedDonorSharing {
                stamp: donor_stamp,
                binding: sb,
                runs: CachedDonorRuns::Unloaded,
            },
        );
        open_source = Some(sf);
    }

    let sb = match donor_cache
        .slots
        .get(&slot_idx)
        .expect("donor binding cached")
        .binding
    {
        Observed::Ready(b) => b,
        Observed::Unsupported(c) => {
            return Ok(PairSharing {
                verdict: SharingVerdict::Unknown(unknown_reason_from_unsupported(c)),
                inode: fallback_inode,
            });
        }
        Observed::Unresolved(_) => {
            return Ok(PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping),
                inode: fallback_inode,
            });
        }
    };

    let tb = match layout_cache
        .layout_binding(&target_file)
        .map_err(PairProbeError::target)?
    {
        Observed::Ready(b) => b,
        Observed::Unsupported(c) => {
            return Ok(PairSharing {
                verdict: SharingVerdict::Unknown(unknown_reason_from_unsupported(c)),
                inode: fallback_inode,
            });
        }
        Observed::Unresolved(_) => {
            return Ok(PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping),
                inode: fallback_inode,
            });
        }
    };

    let inode = classify_inode_relation(sb, tb, target_file.stamp().links);
    if sb.domain != tb.domain {
        return Ok(PairSharing {
            verdict: SharingVerdict::Unknown(SharingUnknownReason::DifferentLayoutDomain),
            inode,
        });
    }

    if len == 0 {
        if let Some(sf) = &open_source
            && !matches!(
                sf.verify()
                    .map_err(|e| PairProbeError::donor(Error::from(e)))?,
                Observed::Ready(())
            )
        {
            return Ok(PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping),
                inode,
            });
        }
        if !matches!(
            target_file
                .verify()
                .map_err(|e| PairProbeError::target(Error::from(e)))?,
            Observed::Ready(())
        ) {
            return Ok(PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping),
                inode,
            });
        }
        return Ok(PairSharing {
            verdict: SharingVerdict::VacuousEmpty,
            inode,
        });
    }

    let reused_cached_donor_runs = cache_valid
        && matches!(
            donor_cache
                .slots
                .get(&slot_idx)
                .expect("donor binding cached")
                .runs,
            CachedDonorRuns::Ready(_)
        );
    let need_load = matches!(
        donor_cache
            .slots
            .get(&slot_idx)
            .expect("donor binding cached")
            .runs,
        CachedDonorRuns::Unloaded
    );
    if need_load {
        let sf = match open_source.take() {
            Some(f) => f,
            None => match RegularFile::open(donor_path, donor_meta)
                .map_err(|e| PairProbeError::donor(Error::from(e)))?
            {
                Observed::Ready(f) => f,
                Observed::Unsupported(c) => {
                    return Ok(PairSharing {
                        verdict: SharingVerdict::Unknown(unknown_reason_from_unsupported(c)),
                        inode,
                    });
                }
                Observed::Unresolved(_) => {
                    return Ok(PairSharing {
                        verdict: SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping),
                        inode,
                    });
                }
            },
        };
        donor_cache.stats.donor_fiemap_probes += 1;
        match collect_donor_runs(&sf, len).map_err(PairProbeError::donor)? {
            CollectRunsOutcome::Ready(runs) => {
                donor_cache
                    .slots
                    .get_mut(&slot_idx)
                    .expect("donor binding cached")
                    .runs = CachedDonorRuns::Ready(runs);
            }
            CollectRunsOutcome::Unknown(reason) => {
                donor_cache
                    .slots
                    .get_mut(&slot_idx)
                    .expect("donor binding cached")
                    .runs = CachedDonorRuns::Unknown(reason);
            }
            CollectRunsOutcome::TransientUnresolved => {
                return Ok(PairSharing {
                    verdict: SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping),
                    inode,
                });
            }
            CollectRunsOutcome::TooManyRuns => {
                donor_cache
                    .slots
                    .get_mut(&slot_idx)
                    .expect("donor binding cached")
                    .runs = CachedDonorRuns::TooManyRuns;
                open_source = Some(sf);
            }
        }
    }

    if reused_cached_donor_runs {
        donor_cache.stats.donor_run_reuses += 1;
    }

    let verdict = match &donor_cache
        .slots
        .get(&slot_idx)
        .expect("donor binding cached")
        .runs
    {
        CachedDonorRuns::Unknown(reason) => SharingVerdict::Unknown(*reason),
        CachedDonorRuns::Ready(donor_runs) => {
            let v = if inode == InodeRelation::SameInode {
                compare_extent_runs(len, donor_runs, donor_runs)
            } else {
                donor_cache.stats.target_fiemap_probes += 1;
                let mut src_iter = donor_runs.iter().copied();
                let mut tgt_cursor = LayoutCursor::default();
                compare_extent_streams(
                    len,
                    || Ok(SharingStreamItem::Run(src_iter.next())),
                    || {
                        cursor_next_for_sharing(&mut tgt_cursor, len, |start, end| {
                            target_file
                                .fiemap_page(start, end)
                                .map_err(|e| PairProbeError::target(Error::from(e)))
                        })
                    },
                )?
            };
            if !matches!(
                target_file
                    .verify()
                    .map_err(|e| PairProbeError::target(Error::from(e)))?,
                Observed::Ready(())
            ) {
                SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping)
            } else {
                v
            }
        }
        CachedDonorRuns::TooManyRuns => {
            let sf = match open_source.take() {
                Some(f) => f,
                None => match RegularFile::open(donor_path, donor_meta)
                    .map_err(|e| PairProbeError::donor(Error::from(e)))?
                {
                    Observed::Ready(f) => f,
                    Observed::Unsupported(c) => {
                        return Ok(PairSharing {
                            verdict: SharingVerdict::Unknown(unknown_reason_from_unsupported(c)),
                            inode,
                        });
                    }
                    Observed::Unresolved(_) => {
                        return Ok(PairSharing {
                            verdict: SharingVerdict::Unknown(
                                SharingUnknownReason::UnresolvedMapping,
                            ),
                            inode,
                        });
                    }
                },
            };
            if !need_load {
                donor_cache.stats.donor_fiemap_probes += 1;
            }
            donor_cache.stats.target_fiemap_probes += 1;
            let mut src_cursor = LayoutCursor::default();
            let mut tgt_cursor = LayoutCursor::default();
            let v = compare_extent_streams(
                len,
                || {
                    cursor_next_for_sharing(&mut src_cursor, len, |start, end| {
                        sf.fiemap_page(start, end)
                            .map_err(|e| PairProbeError::donor(Error::from(e)))
                    })
                },
                || {
                    cursor_next_for_sharing(&mut tgt_cursor, len, |start, end| {
                        target_file
                            .fiemap_page(start, end)
                            .map_err(|e| PairProbeError::target(Error::from(e)))
                    })
                },
            )?;
            let src_ok = matches!(
                sf.verify()
                    .map_err(|e| PairProbeError::donor(Error::from(e)))?,
                Observed::Ready(())
            );
            let tgt_ok = matches!(
                target_file
                    .verify()
                    .map_err(|e| PairProbeError::target(Error::from(e)))?,
                Observed::Ready(())
            );
            if !src_ok || !tgt_ok {
                SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping)
            } else {
                v
            }
        }
        CachedDonorRuns::Unloaded => unreachable!("unloaded donor runs loaded above"),
    };

    Ok(PairSharing { verdict, inode })
}

/// Freshly probe pairwise Btrfs extent sharing and inode-privacy relation between
/// `(donor_path, target_path)` using fresh `lstat` metadata and uncached `FIEMAP` queries.
///
/// Returns `Ok(None)` when either path is not a regular file or their logical lengths differ.
/// Never reuses any cached donor layout runs, making it suitable for post-repair verification
/// and independent test assertions.
pub fn probe_pair_sharing_fresh(
    donor_path: &Path,
    target_path: &Path,
) -> Result<Option<PairSharing>, PairProbeError> {
    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    {
        let mut local_layout = LayoutBindingCache::new();
        probe_pair_sharing_fresh_inner(
            donor_path,
            target_path,
            LayoutCacheRef::Local(&mut local_layout),
        )
    }
    #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
    {
        probe_pair_sharing_fresh_fallback(donor_path, target_path)
    }
}

/// Freshly probe pairwise Btrfs extent sharing and inode-privacy relation between
/// `(donor_path, target_path)` using fresh `lstat` metadata and uncached `FIEMAP` queries,
/// while sharing `resources`'s per-walk `st_dev` Btrfs identity cache.
pub fn probe_pair_sharing_fresh_with_resources(
    donor_path: &Path,
    target_path: &Path,
    resources: &ObservationResources,
) -> Result<Option<PairSharing>, PairProbeError> {
    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    {
        probe_pair_sharing_fresh_inner(
            donor_path,
            target_path,
            LayoutCacheRef::Resources(resources),
        )
    }
    #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
    {
        let _ = resources;
        probe_pair_sharing_fresh_fallback(donor_path, target_path)
    }
}

/// Pure-metadata, zero-`FIEMAP` fresh inode-privacy probe between `(donor_path, target_path)`.
///
/// Uses fresh `symlink_metadata` on both paths and classifies `(st_dev, st_ino)` equality
/// (`SameInode`) and `target.nlink() > 1` (`DistinctMultiplyLinkedInode`) strictly from
/// `Metadata` — **independent of file length**, issuing ZERO `FIEMAP` syscalls, and working
/// on every Unix filesystem even when the `file-comparison` feature is disabled.
///
/// Returns `Ok(None)` when either path is not a regular file.
pub fn probe_pair_inode_relation_fresh(
    donor_path: &Path,
    target_path: &Path,
) -> Result<Option<InodeRelation>, PairProbeError> {
    let donor_meta = fs::symlink_metadata(donor_path).map_err(|source| {
        PairProbeError::donor(Error::Io {
            path: donor_path.to_path_buf(),
            operation: "stat donor for inode privacy check",
            source,
        })
    })?;
    let target_meta = fs::symlink_metadata(target_path).map_err(|source| {
        PairProbeError::target(Error::Io {
            path: target_path.to_path_buf(),
            operation: "stat target for inode privacy check",
            source,
        })
    })?;
    if !donor_meta.file_type().is_file() || !target_meta.file_type().is_file() {
        return Ok(None);
    }
    Ok(Some(classify_inode_relation_metadata(
        &donor_meta,
        &target_meta,
    )))
}

/// Post-repair pairwise Btrfs extent-sharing verification with hybrid donor extent reuse.
///
/// - ALWAYS opens and `FIEMAP_FLAG_SYNC`-probes the repaired `target_path` completely fresh.
/// - For the donor at `slot_idx`, checks fresh `symlink_metadata(donor_path)` against
///   `donor_cache` under the stable-layout assumption:
///   - If the cached `ObjectStamp` matches, `binding` is `Ready`, and `runs` is already `Ready`
///     (flushed via `FIEMAP_FLAG_SYNC` earlier in this exact directory step), compares the fresh
///     target probe against the cached donor extent runs directly (0 donor opens, 0 donor
///     FIEMAPs). Note that `ObjectStamp` is not a live write-generation counter; callers
///     requiring an uncached two-sided probe without donor-map reuse should use
///     [`probe_pair_sharing_fresh`].
///   - Otherwise (cold cache, `Unloaded`, `Unknown(_)` such as pre-`FICLONE` delalloc,
///     `TooManyRuns`, or changed donor stamp), probes the donor fresh ONCE, updates
///     `donor_cache[slot_idx]`, and shares that fresh donor map with remaining peers.
/// - Shares `resources`'s per-walk `st_dev` Btrfs identity cache.
///
/// Returns `Ok(None)` when either path is not a regular file or their logical lengths differ.
#[doc(hidden)]
pub fn probe_pair_sharing_verify_repaired(
    slot_idx: usize,
    donor_path: &Path,
    target_path: &Path,
    donor_cache: &mut DonorSharingCache,
    resources: &ObservationResources,
) -> Result<Option<PairSharing>, PairProbeError> {
    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    {
        probe_pair_sharing_with_cache(
            slot_idx,
            donor_path,
            target_path,
            donor_cache,
            LayoutCacheRef::Resources(resources),
            true,
        )
    }
    #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
    {
        let _ = (slot_idx, donor_cache, resources);
        probe_pair_sharing_fresh_fallback(donor_path, target_path)
    }
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
fn probe_pair_sharing_fresh_inner(
    donor_path: &Path,
    target_path: &Path,
    layout_cache: LayoutCacheRef<'_>,
) -> Result<Option<PairSharing>, PairProbeError> {
    let mut fresh_cache = DonorSharingCache::new();
    probe_pair_sharing_with_cache(
        0,
        donor_path,
        target_path,
        &mut fresh_cache,
        layout_cache,
        false,
    )
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
fn probe_pair_sharing_with_cache(
    slot_idx: usize,
    donor_path: &Path,
    target_path: &Path,
    donor_cache: &mut DonorSharingCache,
    layout_cache: LayoutCacheRef<'_>,
    refresh_non_ready_donor: bool,
) -> Result<Option<PairSharing>, PairProbeError> {
    let donor_meta = fs::symlink_metadata(donor_path).map_err(|source| {
        PairProbeError::donor(Error::Io {
            path: donor_path.to_path_buf(),
            operation: "stat donor for sharing verification",
            source,
        })
    })?;
    let target_meta = fs::symlink_metadata(target_path).map_err(|source| {
        PairProbeError::target(Error::Io {
            path: target_path.to_path_buf(),
            operation: "stat target for sharing verification",
            source,
        })
    })?;
    if !donor_meta.file_type().is_file()
        || !target_meta.file_type().is_file()
        || donor_meta.len() != target_meta.len()
    {
        return Ok(None);
    }

    probe_pair_sharing_live(
        slot_idx,
        donor_path,
        &donor_meta,
        target_path,
        &target_meta,
        donor_cache,
        layout_cache,
        refresh_non_ready_donor,
    )
    .map(Some)
}

#[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
fn probe_pair_sharing_fresh_fallback(
    donor_path: &Path,
    target_path: &Path,
) -> Result<Option<PairSharing>, PairProbeError> {
    let donor_meta = fs::symlink_metadata(donor_path).map_err(|source| {
        PairProbeError::donor(Error::Io {
            path: donor_path.to_path_buf(),
            operation: "stat donor for sharing verification",
            source,
        })
    })?;
    let target_meta = fs::symlink_metadata(target_path).map_err(|source| {
        PairProbeError::target(Error::Io {
            path: target_path.to_path_buf(),
            operation: "stat target for sharing verification",
            source,
        })
    })?;
    if !donor_meta.file_type().is_file()
        || !target_meta.file_type().is_file()
        || donor_meta.len() != target_meta.len()
    {
        return Ok(None);
    }
    Ok(Some(PairSharing {
        verdict: SharingVerdict::Unknown(SharingUnknownReason::BackendUnavailable),
        inode: classify_inode_relation_metadata(&donor_meta, &target_meta),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use diff_dirs_tree_observe::layout::{
        LayoutCursor, LayoutDomain, LayoutPage, MAX_PAGES, RawExtent,
    };
    use std::convert::Infallible;

    fn run(logical: u64, length: u64, physical: Option<u64>) -> LayoutRun {
        LayoutRun {
            logical,
            length,
            physical,
        }
    }

    fn compare_pages(
        len: u64,
        src_pages: Vec<Vec<RawExtent>>,
        tgt_pages: Vec<Vec<RawExtent>>,
    ) -> SharingVerdict {
        let mut src_cursor = LayoutCursor::default();
        let mut tgt_cursor = LayoutCursor::default();
        let mut src_iter = src_pages.into_iter();
        let mut tgt_iter = tgt_pages.into_iter();
        compare_extent_streams::<Infallible>(
            len,
            || {
                cursor_next_for_sharing(&mut src_cursor, len, |_, _| {
                    Ok(Observed::Ready(LayoutPage {
                        extents: src_iter.next().unwrap_or_default(),
                    }))
                })
            },
            || {
                cursor_next_for_sharing(&mut tgt_cursor, len, |_, _| {
                    Ok(Observed::Ready(LayoutPage {
                        extents: tgt_iter.next().unwrap_or_default(),
                    }))
                })
            },
        )
        .unwrap()
    }

    #[test]
    fn split_vs_coalesced_contiguous_physical_extents_are_fully_shared() {
        let coalesced = [run(0, 8192, Some(0x10_0000))];
        let split = [
            run(0, 4096, Some(0x10_0000)),
            run(4096, 4096, Some(0x10_1000)),
        ];
        assert_eq!(
            compare_extent_runs(8192, &coalesced, &split),
            SharingVerdict::FullyShared { shared_bytes: 8192 }
        );
        assert_eq!(
            compare_extent_runs(8192, &split, &coalesced),
            SharingVerdict::FullyShared { shared_bytes: 8192 }
        );

        // Multi-boundary asymmetric splits across a shared hole + shared data extents.
        let src = [
            run(0, 4096, Some(0x20_0000)),
            run(4096, 4096, None),
            run(8192, 8192, Some(0x30_0000)),
        ];
        let tgt = [
            run(0, 1024, Some(0x20_0000)),
            run(1024, 3072, Some(0x20_0400)),
            run(4096, 2048, None),
            run(6144, 2048, None),
            run(8192, 3000, Some(0x30_0000)),
            run(11192, 5192, Some(0x30_0000 + 3000)),
        ];
        assert_eq!(
            compare_extent_runs(16384, &src, &tgt),
            SharingVerdict::FullyShared {
                shared_bytes: 12288
            }
        );
    }

    #[test]
    fn partial_cow_overwrite_reports_exact_shared_and_unshared_bytes() {
        let donor = [run(0, 16384, Some(0x40_0000))];
        let cow_target = [
            run(0, 12288, Some(0x40_0000)),
            run(12288, 4096, Some(0x90_0000)),
        ];
        assert_eq!(
            compare_extent_runs(16384, &donor, &cow_target),
            SharingVerdict::NotFullyShared {
                shared_bytes: 12288,
                unshared_bytes: 4096,
            }
        );
    }

    #[test]
    fn two_files_shared_with_different_third_files_are_not_fully_shared() {
        // Both files have FIEMAP_EXTENT_SHARED (0x2000) set because each is reflinked to a
        // *different* third file, so their physical addresses differ completely!
        let verdict = compare_pages(
            16384,
            vec![vec![RawExtent::new(0, 0x50_0000, 16384, 1 | 0x2000)]],
            vec![vec![RawExtent::new(0, 0x60_0000, 16384, 1 | 0x2000)]],
        );
        assert_eq!(
            verdict,
            SharingVerdict::NotFullyShared {
                shared_bytes: 0,
                unshared_bytes: 16384,
            }
        );
    }

    #[test]
    fn vacuous_empty_vacuous_sparse_holes_and_hole_vs_allocated_mismatch() {
        assert_eq!(
            compare_extent_runs(0, &[], &[]),
            SharingVerdict::VacuousEmpty
        );

        let holes_one = [run(0, 16384, None)];
        let holes_two = [run(0, 8192, None), run(8192, 8192, None)];
        assert_eq!(
            compare_extent_runs(16384, &holes_one, &holes_two),
            SharingVerdict::VacuousSparseHoles
        );

        let allocated = [run(0, 16384, Some(0x70_0000))];
        assert_eq!(
            compare_extent_runs(16384, &holes_one, &allocated),
            SharingVerdict::NotFullyShared {
                shared_bytes: 0,
                unshared_bytes: 16384,
            }
        );
        assert_eq!(
            compare_extent_runs(16384, &allocated, &holes_one),
            SharingVerdict::NotFullyShared {
                shared_bytes: 0,
                unshared_bytes: 16384,
            }
        );
    }

    #[test]
    fn inode_relation_classification_distinguishes_same_private_and_multiply_linked() {
        let dom_a = LayoutDomain {
            unique_mount: 11,
            filesystem: [1; 16],
        };
        let dom_b = LayoutDomain {
            unique_mount: 22,
            filesystem: [2; 16],
        };
        let src = LayoutBinding {
            domain: dom_a,
            subvolume: 256,
            inode: 42,
        };
        // Exact same (domain, subvolume, inode): hardlink alias!
        assert_eq!(
            classify_inode_relation(src, src, 2),
            InodeRelation::SameInode
        );

        // Same inode number in a DIFFERENT subvolume is distinct!
        let other_subvol = LayoutBinding {
            domain: dom_a,
            subvolume: 257,
            inode: 42,
        };
        assert_eq!(
            classify_inode_relation(src, other_subvol, 1),
            InodeRelation::DistinctPrivateInode
        );
        assert_eq!(
            classify_inode_relation(src, other_subvol, 3),
            InodeRelation::DistinctMultiplyLinkedInode
        );

        // Different domain is distinct!
        let other_dom = LayoutBinding {
            domain: dom_b,
            subvolume: 256,
            inode: 42,
        };
        assert_eq!(
            classify_inode_relation(src, other_dom, 1),
            InodeRelation::DistinctPrivateInode
        );

        // Different inode in same subvolume: private (nlink==1) vs multiply-linked (nlink>1).
        let sibling = LayoutBinding {
            domain: dom_a,
            subvolume: 256,
            inode: 99,
        };
        assert_eq!(
            classify_inode_relation(src, sibling, 1),
            InodeRelation::DistinctPrivateInode
        );
        assert_eq!(
            classify_inode_relation(src, sibling, 2),
            InodeRelation::DistinctMultiplyLinkedInode
        );
    }

    #[test]
    fn unknown_verdicts_cover_inline_encoded_delalloc_unsupported_different_domain_and_unresolved_mappings()
     {
        // Inline extent (FIEMAP_EXTENT_DATA_INLINE = 0x200 | NOT_ALIGNED = 0x100) -> Inline.
        assert_eq!(
            compare_pages(
                64,
                vec![vec![RawExtent::new(0, 0, 64, 1 | 0x200 | 0x100)]],
                vec![vec![RawExtent::new(0, 0, 64, 1 | 0x200 | 0x100)]],
            ),
            SharingVerdict::Unknown(SharingUnknownReason::Inline)
        );
        // Inline + encoded (compressed inline leaf) still classifies as Inline first.
        assert_eq!(
            compare_pages(
                64,
                vec![vec![RawExtent::new(0, 0, 64, 1 | 0x200 | 0x8)]],
                vec![vec![RawExtent::new(0, 0, 64, 1 | 0x200 | 0x8)]],
            ),
            SharingVerdict::Unknown(SharingUnknownReason::Inline)
        );
        // Encoded / compressed extent (FIEMAP_EXTENT_ENCODED = 0x8) -> EncodedOrCompressed.
        assert_eq!(
            compare_pages(
                16384,
                vec![vec![RawExtent::new(0, 0x1000, 16384, 1 | 0x2000)]],
                vec![vec![RawExtent::new(0, 0x1000, 16384, 1 | 0x8)]],
            ),
            SharingVerdict::Unknown(SharingUnknownReason::EncodedOrCompressed)
        );
        // Delalloc (0x4 | 0x2) and unwritten (0x800) -> DelallocOrUnwritten.
        assert_eq!(
            compare_pages(
                4096,
                vec![vec![RawExtent::new(0, 0, 4096, 1 | 0x4 | 0x2)]],
                vec![vec![RawExtent::new(0, 0, 4096, 1 | 0x4 | 0x2)]],
            ),
            SharingVerdict::Unknown(SharingUnknownReason::DelallocOrUnwritten)
        );
        assert_eq!(
            compare_pages(
                4096,
                vec![vec![RawExtent::new(0, 0x1000, 4096, 1 | 0x800)]],
                vec![vec![RawExtent::new(0, 0x1000, 4096, 1 | 0x800)]],
            ),
            SharingVerdict::Unknown(SharingUnknownReason::DelallocOrUnwritten)
        );
        // Bare NOT_ALIGNED (0x100) without inline -> UnsupportedMapping.
        assert_eq!(
            compare_pages(
                64,
                vec![vec![RawExtent::new(0, 0, 64, 1 | 0x100)]],
                vec![vec![RawExtent::new(0, 0, 64, 1 | 0x100)]],
            ),
            SharingVerdict::Unknown(SharingUnknownReason::UnsupportedMapping)
        );

        // DifferentLayoutDomain: even identical physical offsets MUST yield DifferentLayoutDomain!
        let bind_a = LayoutBinding {
            domain: LayoutDomain {
                unique_mount: 1,
                filesystem: [0xaa; 16],
            },
            subvolume: 256,
            inode: 10,
        };
        let bind_b = LayoutBinding {
            domain: LayoutDomain {
                unique_mount: 2,
                filesystem: [0xaa; 16],
            },
            subvolume: 256,
            inode: 10,
        };
        let same_phys = [run(0, 8192, Some(0x10_0000))];
        assert_eq!(
            compare_bound_extent_runs(bind_a, bind_b, 1, 8192, &same_phys, &same_phys),
            PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::DifferentLayoutDomain),
                inode: InodeRelation::DistinctPrivateInode,
            }
        );

        // Truncated or gapped runs -> UnresolvedMapping.
        assert_eq!(
            compare_extent_runs(
                8192,
                &[run(0, 4096, Some(0x1000))],
                &[run(0, 8192, Some(0x1000))]
            ),
            SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping)
        );
        assert_eq!(
            compare_extent_runs(
                8192,
                &[run(0, 2048, Some(0x1000)), run(4096, 4096, Some(0x2000))],
                &[run(0, 8192, Some(0x1000))]
            ),
            SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping)
        );

        // MAX_PAGES observation limit -> UnresolvedMapping.
        let mut src_cursor = LayoutCursor::default();
        let mut tgt_cursor = LayoutCursor::default();
        let huge_len = (MAX_PAGES as u64) + 16;
        let verdict = compare_extent_streams::<Infallible>(
            huge_len,
            || {
                cursor_next_for_sharing(&mut src_cursor, huge_len, |start, _| {
                    Ok(Observed::Ready(LayoutPage {
                        extents: vec![RawExtent::new(start, 0x10000 + start, 1, 0)],
                    }))
                })
            },
            || {
                cursor_next_for_sharing(&mut tgt_cursor, huge_len, |start, _| {
                    Ok(Observed::Ready(LayoutPage {
                        extents: vec![RawExtent::new(start, 0x10000 + start, 1, 0)],
                    }))
                })
            },
        )
        .unwrap();
        assert_eq!(
            verdict,
            SharingVerdict::Unknown(SharingUnknownReason::UnresolvedMapping)
        );
    }

    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    #[test]
    fn probe_pair_sharing_fresh_with_resources_reuses_per_walk_layout_cache() {
        use crate::test_support::{Fixture, file};

        let target_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let fixture = if target_dir.is_dir() {
            Fixture::new_in(&target_dir)
        } else {
            Fixture::new()
        };
        let d1 = fixture.original.join("one.bin");
        let t1 = fixture.target.join("one.bin");
        let d2 = fixture.original.join("two.bin");
        let t2 = fixture.target.join("two.bin");
        file(&d1, &[1u8; 65536]);
        file(&t1, &[1u8; 65536]);
        file(&d2, &[2u8; 65536]);
        file(&t2, &[2u8; 65536]);

        let resources = ObservationResources::default();
        assert_eq!(resources.layout_binding_cache_stats(), (0, 0, 0));

        let p1 = probe_pair_sharing_fresh_with_resources(&d1, &t1, &resources).unwrap();
        assert_eq!(p1, probe_pair_sharing_fresh(&d1, &t1).unwrap());
        let (devs1, hits1, misses1) = resources.layout_binding_cache_stats();
        assert_eq!(devs1, 1);
        assert_eq!(misses1, 1);
        assert!(
            hits1 <= 1,
            "first pair on one st_dev yields 1 miss (donor) and at most 1 hit (target if Btrfs), got hits={hits1}"
        );

        let p2 = probe_pair_sharing_fresh_with_resources(&d2, &t2, &resources).unwrap();
        assert_eq!(p2, probe_pair_sharing_fresh(&d2, &t2).unwrap());
        let (devs2, hits2, misses2) = resources.layout_binding_cache_stats();
        assert_eq!(devs2, 1);
        assert_eq!(
            misses2, 1,
            "second pair on the same st_dev must not re-probe device identity"
        );
        assert!(hits2 > hits1, "second pair must hit per-walk st_dev cache");
    }

    #[cfg(all(target_os = "linux", feature = "file-comparison"))]
    #[test]
    fn probe_pair_sharing_verify_repaired_reuses_ready_donor_refreshes_delalloc_and_catches_unshared()
     {
        use crate::test_support::{Fixture, file};
        use std::process::Command;

        let target_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let fixture = if target_dir.is_dir() {
            Fixture::new_in(&target_dir)
        } else {
            Fixture::new()
        };
        let payload: Vec<u8> = (0..(64 * 1024))
            .map(|i| ((i * 73 + 17) & 0xff) as u8)
            .collect();
        let donor = fixture.original.join("blob.bin");
        let shared_a = fixture.target.join("shared_a.bin");
        let shared_b = fixture.target.join("shared_b.bin");
        let unshared = fixture.target.join("unshared.bin");
        file(&donor, &payload);
        file(&unshared, &payload);

        // Create two reflinked receivers if running on Btrfs/reflink-capable FS.
        let cp_a = Command::new("cp")
            .arg("--reflink=always")
            .arg(&donor)
            .arg(&shared_a)
            .status();
        let Ok(status_a) = cp_a else { return };
        if !status_a.success() {
            return;
        }
        assert!(
            Command::new("cp")
                .arg("--reflink=always")
                .arg(&donor)
                .arg(&shared_b)
                .status()
                .unwrap()
                .success()
        );

        let resources = ObservationResources::default();
        let mut cache = DonorSharingCache::new();

        // 1. Cold cache: probes donor ONCE and target ONCE, populates cache[7] with Ready runs.
        let r1 = probe_pair_sharing_verify_repaired(7, &donor, &shared_a, &mut cache, &resources)
            .unwrap()
            .unwrap();
        if !matches!(r1.verdict, SharingVerdict::FullyShared { .. }) {
            // Non-Btrfs reflink filesystem (e.g. XFS) returns BackendUnavailable.
            return;
        }
        assert_eq!(r1.inode, InodeRelation::DistinctPrivateInode);
        assert_eq!(
            cache.stats(),
            DonorSharingCacheStats {
                donor_fiemap_probes: 1,
                donor_run_reuses: 0,
                target_fiemap_probes: 1,
            }
        );

        // 2. Warm cache on peer receiver B: reuses cached Ready donor runs (0 donor FIEMAPs!).
        let r2 = probe_pair_sharing_verify_repaired(7, &donor, &shared_b, &mut cache, &resources)
            .unwrap()
            .unwrap();
        assert_eq!(r2, r1);
        assert_eq!(
            cache.stats(),
            DonorSharingCacheStats {
                donor_fiemap_probes: 1,
                donor_run_reuses: 1,
                target_fiemap_probes: 2,
            }
        );

        // 3. Warm cache against an UNSHARED target: fresh target FIEMAP still catches NotFullyShared!
        let r3 = probe_pair_sharing_verify_repaired(7, &donor, &unshared, &mut cache, &resources)
            .unwrap()
            .unwrap();
        assert_eq!(
            r3,
            PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 0,
                    unshared_bytes: 64 * 1024,
                },
                inode: InodeRelation::DistinctPrivateInode,
            }
        );
        assert_eq!(
            cache.stats(),
            DonorSharingCacheStats {
                donor_fiemap_probes: 1,
                donor_run_reuses: 2,
                target_fiemap_probes: 3,
            }
        );

        // 4. Cached Unknown(DelallocOrUnwritten) prior to FICLONE: verify_repaired MUST refresh
        //    donor fresh ONCE, upgrade the slot to Ready, and reuse it on subsequent peers!
        cache.slots.get_mut(&7).expect("slot 7 cached").runs =
            CachedDonorRuns::Unknown(SharingUnknownReason::DelallocOrUnwritten);
        let r4 = probe_pair_sharing_verify_repaired(7, &donor, &shared_a, &mut cache, &resources)
            .unwrap()
            .unwrap();
        assert_eq!(r4, r1);
        assert_eq!(
            cache.stats(),
            DonorSharingCacheStats {
                donor_fiemap_probes: 2,
                donor_run_reuses: 2,
                target_fiemap_probes: 4,
            }
        );
        let r5 = probe_pair_sharing_verify_repaired(7, &donor, &shared_b, &mut cache, &resources)
            .unwrap()
            .unwrap();
        assert_eq!(r5, r1);
        assert_eq!(
            cache.stats(),
            DonorSharingCacheStats {
                donor_fiemap_probes: 2,
                donor_run_reuses: 3,
                target_fiemap_probes: 5,
            }
        );

        // 5. Donor stamp change (different mtime/ctime): cache must invalidate and re-probe donor fresh.
        let mut alt = payload.clone();
        alt[0] ^= 0xff;
        std::fs::write(&donor, &alt).unwrap();
        let r6 = probe_pair_sharing_verify_repaired(7, &donor, &shared_a, &mut cache, &resources)
            .unwrap()
            .unwrap();
        assert!(matches!(r6.verdict, SharingVerdict::NotFullyShared { .. }));
        assert_eq!(cache.stats().donor_fiemap_probes, 3);
    }

    #[cfg(not(all(target_os = "linux", feature = "file-comparison")))]
    #[test]
    fn donor_sharing_cache_is_truly_zero_sized_when_backend_inactive() {
        assert_eq!(std::mem::size_of::<DonorSharingCache>(), 0);
        let cache = DonorSharingCache::new();
        assert!(cache.is_empty());
        assert_eq!(cache.stats(), DonorSharingCacheStats::default());
    }

    #[cfg(unix)]
    #[test]
    fn probe_pair_inode_relation_fresh_classifies_unequal_lengths_and_hardlinks_without_fiemap() {
        use crate::test_support::{Fixture, file};

        let fixture = Fixture::new();
        let donor = fixture.original.join("x");
        let target_linked = fixture.target.join("x");
        let outside = fixture.target.join("outside_alias");
        let target_same = fixture.target.join("same_inode");
        let target_private = fixture.target.join("private");
        let dir = fixture.target.join("subdir");

        // 64 B donor vs 63 B hardlinked target (outside alias, nlink == 2) — unequal lengths!
        file(&donor, &[b'd'; 64]);
        file(&target_linked, &[b'r'; 63]);
        fs::hard_link(&target_linked, &outside).unwrap();
        fs::hard_link(&donor, &target_same).unwrap();
        file(&target_private, &[b'p'; 17]);
        fs::create_dir(&dir).unwrap();

        assert_eq!(
            probe_pair_inode_relation_fresh(&donor, &target_linked).unwrap(),
            Some(InodeRelation::DistinctMultiplyLinkedInode)
        );
        assert_eq!(
            probe_pair_inode_relation_fresh(&donor, &target_same).unwrap(),
            Some(InodeRelation::SameInode)
        );
        assert_eq!(
            probe_pair_inode_relation_fresh(&donor, &target_private).unwrap(),
            Some(InodeRelation::DistinctPrivateInode)
        );
        assert_eq!(probe_pair_inode_relation_fresh(&donor, &dir).unwrap(), None);
    }

    #[test]
    fn pair_probes_attribute_donor_vs_target_failures_with_typed_side() {
        use crate::test_support::{Fixture, file};

        assert_eq!(inode_privacy_backend_available(), cfg!(unix));

        let fixture = Fixture::new();
        let existing_donor = fixture.original.join("present");
        let existing_target = fixture.target.join("present");
        let missing_donor = fixture.original.join("missing");
        let missing_target = fixture.target.join("missing");
        file(&existing_donor, b"abc");
        file(&existing_target, b"abc");

        let err_donor_inode =
            probe_pair_inode_relation_fresh(&missing_donor, &existing_target).unwrap_err();
        assert_eq!(err_donor_inode.side(), Side::Original);
        assert_eq!(err_donor_inode.error().path(), missing_donor);

        let err_target_inode =
            probe_pair_inode_relation_fresh(&existing_donor, &missing_target).unwrap_err();
        assert_eq!(err_target_inode.side(), Side::Target);
        assert_eq!(err_target_inode.error().path(), missing_target);

        let err_donor_sharing =
            probe_pair_sharing_fresh(&missing_donor, &existing_target).unwrap_err();
        assert_eq!(err_donor_sharing.side(), Side::Original);
        assert_eq!(err_donor_sharing.error().path(), missing_donor);

        let err_target_sharing =
            probe_pair_sharing_fresh(&existing_donor, &missing_target).unwrap_err();
        assert_eq!(err_target_sharing.side(), Side::Target);
        assert_eq!(err_target_sharing.error().path(), missing_target);
    }
}
