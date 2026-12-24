//! Slot-bound `EffectPolicy` lowering from live borrowed `EnrichableLane`s into
//! sealed, validated immediate actions (0 queued future batches, 0 allocations for
//! settled `Keep` leaves).

use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diff_dirs_tree_compare::LaneError;
use diff_dirs_tree_inspect::observation::{
    Available, ChildDescent, DeclaredRole, EnrichableLane, EntrySummary, EntryView, ObservedLane,
    Sides, SourceObservation,
};
use diff_dirs_tree_inspect::{
    Comparison, Error as InspectError, InodeRelation, Kind, PairProbeError, PairSharing,
    SharingUnknownReason, SharingVerdict, Side, XattrNamespace, XattrObservation, XattrSet,
    inode_privacy_backend_available, pair_sharing_backend_available, xattrs_equal,
};
use serde::{Deserialize, Serialize};

use crate::CopyPolicy;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "XattrNamespace")]
enum XattrNamespaceDef {
    UserOnly,
    All,
}

/// Extended attribute (`xattr`) synchronization policy.
///
/// Defaults to [`Self::Disabled`], incurring zero xattr syscalls and zero allocations
/// on the default sync path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum XattrSyncPolicy {
    #[default]
    Disabled,
    BestEffort(#[serde(with = "XattrNamespaceDef")] XattrNamespace),
    Require(#[serde(with = "XattrNamespaceDef")] XattrNamespace),
}

impl XattrSyncPolicy {
    #[inline]
    pub const fn namespace(self) -> Option<XattrNamespace> {
        match self {
            Self::Disabled => None,
            Self::BestEffort(ns) | Self::Require(ns) => Some(ns),
        }
    }

    #[inline]
    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Disabled)
    }

    #[inline]
    pub const fn is_required(self) -> bool {
        matches!(self, Self::Require(_))
    }
}

/// Desired extended attributes and enforcement policy carried on opt-in write payloads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DesiredXattrs {
    pub policy: XattrSyncPolicy,
    pub xattrs: Arc<XattrSet>,
}

/// Action taken when [`SharingPolicy::VerifyRepairedShared`] receives a runtime per-file
/// [`SharingVerdict::Unknown`] (such as inline/compressed extents, different layout domains,
/// or unresolved mappings).
///
/// [`SharingUnknownReason::BackendUnavailable`] always fails closed with
/// [`EffectErrorKind::Unsupported`] regardless of this setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnknownSharingAction {
    /// Conservative default: keep the `Comparison::Equal` target file untouched when sharing
    /// cannot be proven or disproved for a runtime per-file reason (e.g. inline/compressed
    /// extents, different layout domains, or unresolved mappings).
    #[default]
    Keep,
    /// Renew the `Comparison::Equal` target file via `renew_owned` when sharing cannot be proven
    /// for a runtime per-file reason.
    Renew,
}

/// Opt-in equal-file inode-privacy and pairwise Btrfs extent-sharing repair policy for
/// `Comparison::Equal` regular files.
///
/// Defaults to [`Self::Disabled`], incurring zero `FIEMAP` syscalls and zero allocations on
/// the default sync path.
///
/// **Scope:** These policies govern **equal-file repair** during sync (paired
/// `Comparison::Equal` regular files); newly created, mismatched, or type-changing files
/// follow the ordinary writer path and are not separately extent-verified by `VerifyRepairedShared`.
///
/// - [`Self::EnsurePrivateInode`] performs pure-metadata, zero-`FIEMAP` inode-privacy
///   inspection (`SameInode` / `DistinctMultiplyLinkedInode`) and repair on every Unix
///   filesystem without requiring the Linux `file-comparison` backend or
///   [`CopyPolicy::ReflinkRequired`]. Post-repair verification checks `symlink_metadata`
///   strictly (zero `FIEMAP` probes; never credits `sharing_repairs_verified`).
/// - [`Self::BestEffortShared`] probes equal-length files and attempts
///   `CopyPolicy::ReflinkRequired` renewals without post-repair re-probing
///   (`repair_verification_probes == 0`, `sharing_repairs_verified == 0`). When
///   `require_private_inode` is `true`, inode privacy is checked from `Metadata` first
///   regardless of file length so unequal-length hardlinked targets under custom
///   `mtime`-only comparison recipes are still privatized.
/// - [`Self::VerifyRepairedShared`] implements **VerifyRepairs** semantics on repaired equal files:
///   it re-probes ONLY repaired pairs before crediting `sharing_repairs_verified` —
///   probing the staged sibling BEFORE `rename` under [`ReplaceMode::AtomicStagedReplace`],
///   and probing the installed target after install under [`ReplaceMode::DirectReplace`] so
///   both the real install and any unmet verification obligation are reported together.
///   During post-repair verification, the repaired target is always `FIEMAP_FLAG_SYNC`-probed
///   completely fresh and compared against the same directory group's cached `Ready` donor
///   extent map when the donor's `ObjectStamp` still matches under the stable-layout
///   assumption (`ObjectStamp` is not a live write-generation counter; callers requiring an
///   uncached two-sided probe should use [`diff_dirs_tree_inspect::probe_pair_sharing_fresh`]).
///   When `require_private_inode` is `true`, inode privacy is likewise checked from `Metadata`
///   first regardless of file length.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SharingPolicy {
    #[default]
    Disabled,
    /// Pure-metadata, zero-`FIEMAP` inode-privacy mode: privatizes `SameInode` and
    /// `DistinctMultiplyLinkedInode` (`st_nlink > 1`) receiver files on any Unix filesystem
    /// without `file-comparison` or `CopyPolicy::ReflinkRequired`, leaving already-private
    /// files untouched with zero writes.
    EnsurePrivateInode,
    BestEffortShared {
        require_private_inode: bool,
        on_unknown: UnknownSharingAction,
    },
    VerifyRepairedShared {
        require_private_inode: bool,
        on_unknown: UnknownSharingAction,
    },
}

impl SharingPolicy {
    #[inline]
    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Disabled)
    }

    /// Returns `true` when this policy requires the Linux `file-comparison` FIEMAP backend.
    #[inline]
    pub const fn requires_extent_backend(self) -> bool {
        matches!(
            self,
            Self::BestEffortShared { .. } | Self::VerifyRepairedShared { .. }
        )
    }

    /// Returns `true` when this policy requires [`CopyPolicy::ReflinkRequired`] for renewals.
    #[inline]
    pub const fn requires_reflink(self) -> bool {
        matches!(
            self,
            Self::BestEffortShared { .. } | Self::VerifyRepairedShared { .. }
        )
    }

    /// Returns `true` when repaired files undergo post-repair verification (`VerifyRepairs`
    /// extent + privacy verification for `VerifyRepairedShared`, or pure-metadata privacy verification
    /// for `EnsurePrivateInode`).
    #[inline]
    pub const fn verifies_repairs(self) -> bool {
        matches!(self, Self::EnsurePrivateInode | Self::VerifyRepairedShared { .. })
    }

    #[inline]
    pub const fn require_private_inode(self) -> bool {
        match self {
            Self::Disabled => false,
            Self::EnsurePrivateInode => true,
            Self::BestEffortShared {
                require_private_inode,
                ..
            }
            | Self::VerifyRepairedShared {
                require_private_inode,
                ..
            } => require_private_inode,
        }
    }

    #[inline]
    pub const fn on_unknown(self) -> UnknownSharingAction {
        match self {
            Self::Disabled | Self::EnsurePrivateInode => UnknownSharingAction::Keep,
            Self::BestEffortShared { on_unknown, .. } | Self::VerifyRepairedShared { on_unknown, .. } => {
                on_unknown
            }
        }
    }

    #[inline]
    pub const fn mode_label(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::EnsurePrivateInode => "ensure-private-inode",
            Self::BestEffortShared { .. } => "best-effort",
            Self::VerifyRepairedShared { .. } => "verify-repaired",
        }
    }
}

/// Pre-mutation validation status returned by [`validate_sharing_policy`].
///
/// Distinguishes disabled sharing, fully validated settings ([`SharingPolicy::EnsurePrivateInode`]
/// on Unix under any copy policy, or extent-sharing modes with `CopyPolicy::ReflinkRequired` and
/// an available platform `file-comparison` backend), and read-only previews of extent-sharing
/// modes that omitted execution [`CopyPolicy`] (`None`) so copy-policy compatibility remains
/// conditional. On non-Unix platforms without inode/link-count metadata, privacy-requiring modes
/// are rejected pre-mutation with [`EffectErrorKind::Unsupported`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SharingValidation {
    /// [`SharingPolicy::Disabled`]: zero privacy or extent-sharing checks active.
    #[default]
    Disabled,
    /// Policy requirements are satisfied ([`SharingPolicy::EnsurePrivateInode`] on Unix under any
    /// copy policy, or an extent-sharing policy with explicit [`CopyPolicy::ReflinkRequired`] and
    /// an available platform `file-comparison` backend).
    Ready,
    /// An extent-sharing policy (`BestEffortShared` / `VerifyRepairedShared`) validated against an
    /// available platform `file-comparison` backend, but execution [`CopyPolicy`] was omitted
    /// (`None`, e.g. [`SelectionBuilder::preview`]). Copy-policy compatibility
    /// (`CopyPolicy::ReflinkRequired`) remains conditional until execution.
    ConditionalCopyPolicy,
}

impl SharingValidation {
    /// Fold two successful validation statuses monotonically:
    /// `ConditionalCopyPolicy` dominates `Ready`, which dominates `Disabled`.
    #[inline]
    pub(crate) const fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::ConditionalCopyPolicy, _) | (_, Self::ConditionalCopyPolicy) => {
                Self::ConditionalCopyPolicy
            }
            (Self::Ready, _) | (_, Self::Ready) => Self::Ready,
            (Self::Disabled, Self::Disabled) => Self::Disabled,
        }
    }

    /// Returns `true` when copy-policy validation was deferred because execution `CopyPolicy`
    /// was omitted (`None`).
    #[inline]
    pub const fn is_conditional(self) -> bool {
        matches!(self, Self::ConditionalCopyPolicy)
    }

    /// Human-readable disclosure when sharing validation remains conditional on execution settings.
    #[inline]
    pub const fn conditional_note(self) -> Option<&'static str> {
        match self {
            Self::ConditionalCopyPolicy => Some(
                "sharing copy-policy check (CopyPolicy::ReflinkRequired) remains conditional because preview omitted execution CopyPolicy",
            ),
            Self::Disabled | Self::Ready => None,
        }
    }
}

/// Why a `Comparison::Equal` regular file requires renewal under [`SharingPolicy::VerifyRepairedShared`].
///
/// Keeps inode-privacy repair ([`Self::SameInode`], [`Self::LinkedTarget`]) cleanly distinct
/// from physical extent-sharing repair ([`Self::NotFullyShared`]) and unknown-verdict renewal
/// ([`Self::Unknown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharingRenewalTrigger {
    /// Target shares the donor's inode ([`InodeRelation::SameInode`]) while
    /// `require_private_inode` is enabled.
    SameInode,
    /// Target has a distinct inode from donor with `st_nlink > 1`
    /// ([`InodeRelation::DistinctMultiplyLinkedInode`]) while `require_private_inode` is enabled.
    LinkedTarget,
    /// Physical extent probe observed [`SharingVerdict::NotFullyShared`].
    NotFullyShared {
        shared_bytes: u64,
        unshared_bytes: u64,
    },
    /// Physical extent probe observed a runtime [`SharingVerdict::Unknown`] (other than
    /// [`SharingUnknownReason::BackendUnavailable`], which fails closed) and
    /// `on_unknown == UnknownSharingAction::Renew`.
    Unknown(SharingUnknownReason),
}

impl SharingRenewalTrigger {
    /// Stable reason tag passed to [`SelectionBuilder::renew_owned`] and surfaced in
    /// [`PlannedAction::RenewOwned`].
    #[inline]
    pub const fn renew_reason(self) -> &'static str {
        match self {
            Self::SameInode | Self::LinkedTarget => "privatize_shared_inode",
            Self::NotFullyShared { .. } => "repair_btrfs_sharing",
            Self::Unknown(_) => "repair_unknown_sharing",
        }
    }
}

/// Action chosen for a probed `Comparison::Equal` regular file under [`SharingPolicy::VerifyRepairedShared`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharingSlotAction {
    /// Keep the equal target file untouched (`FullyShared`, vacuous, or runtime `Unknown`
    /// under [`UnknownSharingAction::Keep`]).
    Keep,
    /// Renew the equal target file via `renew_owned` for the stated trigger.
    Renew(SharingRenewalTrigger),
}

/// Structured result of evaluating [`SharingPolicy`] on a `Comparison::Equal` slot.
///
/// Preserves either the full [`PairSharing`] observation (`verdict` + `inode`) or a
/// pure-metadata [`InodeRelation`] observation (zero `FIEMAP` probes), whether
/// `require_private_inode` was unsatisfied, and the resulting [`SharingSlotAction`], keeping
/// comparison equality, inode privacy, and physical extent sharing cleanly separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqualFileSharingDecision {
    /// [`SharingPolicy::Disabled`]: zero block-map or privacy checks were performed.
    Disabled,
    /// Slot is not eligible (e.g. symlink, or unequal-length already-private file where
    /// extent-sharing inspection does not apply).
    NotApplicable,
    /// Slot was evaluated strictly via `Metadata` inode identity and link count with ZERO
    /// `FIEMAP` probes — either under [`SharingPolicy::EnsurePrivateInode`] or when
    /// `require_private_inode: true` caught an unequal-length hardlinked target
    /// (`SameInode` / `DistinctMultiplyLinkedInode`) under an extent-sharing policy.
    PrivacyEvaluated {
        inode: InodeRelation,
        privacy_unsatisfied: bool,
        action: SharingSlotAction,
    },
    /// Slot was probed for pairwise extent sharing under [`SharingPolicy::BestEffortShared`]
    /// or [`SharingPolicy::VerifyRepairedShared`].
    Evaluated {
        observed: PairSharing,
        privacy_unsatisfied: bool,
        action: SharingSlotAction,
    },
}

impl EqualFileSharingDecision {
    /// Stable `renew_owned` reason tag when this decision requires renewing the slot.
    #[inline]
    pub const fn renew_reason(self) -> Option<&'static str> {
        match self {
            Self::Evaluated {
                action: SharingSlotAction::Renew(trigger),
                ..
            }
            | Self::PrivacyEvaluated {
                action: SharingSlotAction::Renew(trigger),
                ..
            } => Some(trigger.renew_reason()),
            Self::Disabled
            | Self::NotApplicable
            | Self::Evaluated {
                action: SharingSlotAction::Keep,
                ..
            }
            | Self::PrivacyEvaluated {
                action: SharingSlotAction::Keep,
                ..
            } => None,
        }
    }

    /// Observed [`PairSharing`] if a pairwise extent probe ran on this slot.
    #[inline]
    pub const fn observed(self) -> Option<PairSharing> {
        match self {
            Self::Evaluated { observed, .. } => Some(observed),
            Self::Disabled | Self::NotApplicable | Self::PrivacyEvaluated { .. } => None,
        }
    }

    /// Observed [`InodeRelation`] from either a pure-metadata privacy check or an extent probe.
    #[inline]
    pub const fn inode_relation(self) -> Option<InodeRelation> {
        match self {
            Self::Evaluated { observed, .. } => Some(observed.inode),
            Self::PrivacyEvaluated { inode, .. } => Some(inode),
            Self::Disabled | Self::NotApplicable => None,
        }
    }

    /// Resulting [`SharingSlotAction`] when the slot was evaluated.
    #[inline]
    pub const fn action(self) -> Option<SharingSlotAction> {
        match self {
            Self::Evaluated { action, .. } | Self::PrivacyEvaluated { action, .. } => Some(action),
            Self::Disabled | Self::NotApplicable => None,
        }
    }
}

/// Pure evaluation of a metadata-derived [`InodeRelation`] when receiver inode privacy is required.
///
/// Fails closed with [`EffectErrorKind::Unsupported`] on [`InodeRelation::Unavailable`] rather
/// than silently claiming [`SharingSlotAction::Keep`].
pub fn evaluate_inode_privacy(
    inode: InodeRelation,
    relative: &Path,
) -> Result<EqualFileSharingDecision, EffectError> {
    let (privacy_unsatisfied, action) = match inode {
        InodeRelation::SameInode => (
            true,
            SharingSlotAction::Renew(SharingRenewalTrigger::SameInode),
        ),
        InodeRelation::DistinctMultiplyLinkedInode => (
            true,
            SharingSlotAction::Renew(SharingRenewalTrigger::LinkedTarget),
        ),
        InodeRelation::DistinctPrivateInode => (false, SharingSlotAction::Keep),
        InodeRelation::Unavailable => {
            return Err(EffectError::unsupported(
                "sharing",
                relative,
                "inode privacy inspection requires Unix inode/link-count metadata",
            ));
        }
    };
    Ok(EqualFileSharingDecision::PrivacyEvaluated {
        inode,
        privacy_unsatisfied,
        action,
    })
}

/// Validate sharing policy configuration and platform backend availability before any mutation.
///
/// - Rejects `renew_equal_files && sharing_policy != SharingPolicy::Disabled` with
///   [`EffectErrorKind::InvalidChoice`].
/// - Rejects [`SharingPolicy::EnsurePrivateInode`] and any extent-sharing policy with
///   `require_private_inode: true` with [`EffectErrorKind::Unsupported`] when
///   `!inode_privacy_backend_available()`.
/// - Accepts [`SharingPolicy::EnsurePrivateInode`] under EVERY [`CopyPolicy`] and even when
///   `!pair_sharing_backend_available()` on Unix (returning [`SharingValidation::Ready`]), since
///   inode privatization uses pure `Metadata` checks and works with any copy or reflink.
/// - For extent-sharing policies (`BestEffortShared` / `VerifyRepairedShared`):
///   - Rejects explicit `copy_policy` other than [`CopyPolicy::ReflinkRequired`] with
///     [`EffectErrorKind::InvalidChoice`].
///   - Rejects `!pair_sharing_backend_available()` with [`EffectErrorKind::Unsupported`]
///     before any filesystem mutation occurs.
///   - Returns [`SharingValidation::ConditionalCopyPolicy`] when `copy_policy` is `None`
///     (preview omitting execution settings) so callers can disclose which checks remain
///     conditional.
pub fn validate_sharing_policy(
    sharing_policy: SharingPolicy,
    renew_equal_files: bool,
    copy_policy: Option<CopyPolicy>,
    relative: &Path,
) -> Result<SharingValidation, EffectError> {
    validate_sharing_policy_with_backends(
        sharing_policy,
        renew_equal_files,
        copy_policy,
        relative,
        inode_privacy_backend_available(),
        pair_sharing_backend_available(),
    )
}

fn validate_sharing_policy_with_backends(
    sharing_policy: SharingPolicy,
    renew_equal_files: bool,
    copy_policy: Option<CopyPolicy>,
    relative: &Path,
    inode_privacy_available: bool,
    extent_backend_available: bool,
) -> Result<SharingValidation, EffectError> {
    if sharing_policy == SharingPolicy::Disabled {
        return Ok(SharingValidation::Disabled);
    }
    if renew_equal_files {
        return Err(EffectError::invalid_choice(
            "select",
            relative,
            "renew_equal_files cannot be combined with an active SharingPolicy",
        ));
    }
    if sharing_policy.requires_reflink() {
        match copy_policy {
            Some(CopyPolicy::ReflinkRequired) | None => {}
            Some(_) => {
                return Err(EffectError::invalid_choice(
                    "select",
                    relative,
                    "active SharingPolicy requires CopyPolicy::ReflinkRequired",
                ));
            }
        }
    }
    if sharing_policy.require_private_inode() && !inode_privacy_available {
        return Err(EffectError::unsupported(
            "sharing",
            relative,
            "inode privacy inspection requires Unix inode/link-count metadata",
        ));
    }
    if !sharing_policy.requires_extent_backend() {
        return Ok(SharingValidation::Ready);
    }
    if !extent_backend_available {
        return Err(EffectError::unsupported(
            "sharing",
            relative,
            "pairwise block-sharing inspection requires Linux file-comparison backend",
        ));
    }
    if copy_policy.is_some() {
        Ok(SharingValidation::Ready)
    } else {
        Ok(SharingValidation::ConditionalCopyPolicy)
    }
}

/// Pure evaluation of one probed [`PairSharing`] observation under [`SharingPolicy`].
///
/// - Under [`SharingPolicy::EnsurePrivateInode`], evaluates `pair.inode` directly without
///   requiring an extent backend (does not fail on `BackendUnavailable`, but fails closed
///   with [`EffectErrorKind::Unsupported`] on [`InodeRelation::Unavailable`]).
/// - Under `BestEffortShared` / `VerifyRepairedShared`, defensively fails closed with
///   [`EffectErrorKind::Unsupported`] on [`SharingUnknownReason::BackendUnavailable`]
///   (regardless of `require_private_inode` or `on_unknown`), and on
///   [`InodeRelation::Unavailable`] when `require_private_inode` is `true`, never silently
///   mapping an unavailable backend to `Keep` or `Renew`.
pub fn evaluate_pair_sharing(
    pair: PairSharing,
    sharing_policy: SharingPolicy,
    relative: &Path,
) -> Result<EqualFileSharingDecision, EffectError> {
    let (require_private_inode, on_unknown) = match sharing_policy {
        SharingPolicy::Disabled => return Ok(EqualFileSharingDecision::Disabled),
        SharingPolicy::EnsurePrivateInode => return evaluate_inode_privacy(pair.inode, relative),
        SharingPolicy::BestEffortShared {
            require_private_inode,
            on_unknown,
        }
        | SharingPolicy::VerifyRepairedShared {
            require_private_inode,
            on_unknown,
        } => (require_private_inode, on_unknown),
    };

    if pair.verdict == SharingVerdict::Unknown(SharingUnknownReason::BackendUnavailable) {
        return Err(EffectError::unsupported(
            "sharing",
            relative,
            "pairwise block-sharing inspection requires Linux file-comparison backend",
        ));
    }

    if require_private_inode && pair.inode == InodeRelation::Unavailable {
        return Err(EffectError::unsupported(
            "sharing",
            relative,
            "inode privacy inspection requires Unix inode/link-count metadata",
        ));
    }

    let privacy_unsatisfied =
        require_private_inode && pair.inode != InodeRelation::DistinctPrivateInode;
    let action = if privacy_unsatisfied {
        match pair.inode {
            InodeRelation::SameInode => SharingSlotAction::Renew(SharingRenewalTrigger::SameInode),
            InodeRelation::DistinctMultiplyLinkedInode => {
                SharingSlotAction::Renew(SharingRenewalTrigger::LinkedTarget)
            }
            InodeRelation::DistinctPrivateInode | InodeRelation::Unavailable => {
                unreachable!("privacy_unsatisfied is false for DistinctPrivateInode and Unavailable fails above")
            }
        }
    } else {
        match pair.verdict {
            SharingVerdict::FullyShared { .. }
            | SharingVerdict::VacuousEmpty
            | SharingVerdict::VacuousSparseHoles => SharingSlotAction::Keep,
            SharingVerdict::NotFullyShared {
                shared_bytes,
                unshared_bytes,
            } => SharingSlotAction::Renew(SharingRenewalTrigger::NotFullyShared {
                shared_bytes,
                unshared_bytes,
            }),
            SharingVerdict::Unknown(reason) => match on_unknown {
                UnknownSharingAction::Keep => SharingSlotAction::Keep,
                UnknownSharingAction::Renew => {
                    SharingSlotAction::Renew(SharingRenewalTrigger::Unknown(reason))
                }
            },
        }
    };

    Ok(EqualFileSharingDecision::Evaluated {
        observed: pair,
        privacy_unsatisfied,
        action,
    })
}

/// File count and logical byte total for one [`SharingUnknownReason`] category.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharingUnknownCount {
    pub files: u64,
    pub bytes: u64,
}

impl SharingUnknownCount {
    #[inline]
    pub fn record(&mut self, bytes: u64) {
        self.files += 1;
        self.bytes += bytes;
    }

    #[inline]
    pub fn merge_from(&mut self, other: &Self) {
        self.files += other.files;
        self.bytes += other.bytes;
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.files == 0 && self.bytes == 0
    }
}

/// Per-reason breakdown of [`SharingVerdict::Unknown`] observations (zero heap allocations).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharingUnknownBreakdown {
    pub inline: SharingUnknownCount,
    pub encoded_or_compressed: SharingUnknownCount,
    pub delalloc_or_unwritten: SharingUnknownCount,
    pub different_layout_domain: SharingUnknownCount,
    pub unsupported_mapping: SharingUnknownCount,
    pub unresolved_mapping: SharingUnknownCount,
    pub backend_unavailable: SharingUnknownCount,
}

impl SharingUnknownBreakdown {
    #[inline]
    pub fn record(&mut self, reason: SharingUnknownReason, bytes: u64) {
        match reason {
            SharingUnknownReason::Inline => self.inline.record(bytes),
            SharingUnknownReason::EncodedOrCompressed => self.encoded_or_compressed.record(bytes),
            SharingUnknownReason::DelallocOrUnwritten => self.delalloc_or_unwritten.record(bytes),
            SharingUnknownReason::DifferentLayoutDomain => {
                self.different_layout_domain.record(bytes)
            }
            SharingUnknownReason::UnsupportedMapping => self.unsupported_mapping.record(bytes),
            SharingUnknownReason::UnresolvedMapping => self.unresolved_mapping.record(bytes),
            SharingUnknownReason::BackendUnavailable => self.backend_unavailable.record(bytes),
        }
    }

    #[inline]
    pub fn merge_from(&mut self, other: &Self) {
        self.inline.merge_from(&other.inline);
        self.encoded_or_compressed
            .merge_from(&other.encoded_or_compressed);
        self.delalloc_or_unwritten
            .merge_from(&other.delalloc_or_unwritten);
        self.different_layout_domain
            .merge_from(&other.different_layout_domain);
        self.unsupported_mapping
            .merge_from(&other.unsupported_mapping);
        self.unresolved_mapping
            .merge_from(&other.unresolved_mapping);
        self.backend_unavailable
            .merge_from(&other.backend_unavailable);
    }
}

/// Structured equal-file inode-privacy and pairwise extent-sharing observation/repair accounting.
///
/// Stored behind `Option<Box<SharingAccounting>>` on [`ScopeAccounting`](super::ScopeAccounting)
/// so disabled sharing runs (and already-private [`SharingPolicy::EnsurePrivateInode`] runs)
/// incur zero heap allocations and zero `FIEMAP` syscalls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharingAccounting {
    /// Initial pairwise extent-sharing (`FIEMAP`) observation probes executed during selection
    /// (`0` under [`SharingPolicy::EnsurePrivateInode`] and for pure-metadata unequal-length
    /// privacy checks).
    pub observation_probes: u64,
    /// Observed [`SharingVerdict::FullyShared`] files and their logical shared bytes.
    pub observed_fully_shared_files: u64,
    pub observed_fully_shared_bytes: u64,
    /// Observed [`SharingVerdict::NotFullyShared`] files and their logical shared/unshared bytes.
    pub observed_not_fully_shared_files: u64,
    pub observed_not_fully_shared_shared_bytes: u64,
    pub observed_not_fully_shared_unshared_bytes: u64,
    /// Observed vacuous files (0-byte empty or all-hole sparse), kept strictly separate from shared data.
    pub observed_vacuous_files: u64,
    pub observed_vacuous_empty_files: u64,
    pub observed_vacuous_sparse_files: u64,
    pub observed_vacuous_sparse_bytes: u64,
    /// Observed [`SharingVerdict::Unknown`] files and logical bytes, plus per-reason breakdown.
    pub observed_unknown_files: u64,
    pub observed_unknown_bytes: u64,
    pub observed_unknown_by_reason: SharingUnknownBreakdown,
    /// Subset of observed unknowns kept untouched under [`UnknownSharingAction::Keep`].
    pub unknown_kept_files: u64,
    pub unknown_kept_bytes: u64,
    /// Inode-privacy observations counted separately from physical extent sharing.
    pub observed_same_inode_files: u64,
    pub observed_linked_target_files: u64,
    /// Privacy-triggered renewals attempted and physically installed.
    pub privacy_renewals_attempted: u64,
    pub privacy_renewals_installed: u64,
    /// Extent-sharing renewals attempted and physically installed.
    pub sharing_renewals_attempted: u64,
    pub sharing_renewals_installed: u64,
    /// Repaired equal files confirmed `FullyShared` (or vacuous) with required inode privacy
    /// by post-repair verification (`probe_pair_sharing_verify_repaired`: fresh target `FIEMAP`
    /// compared against the same-group cached `Ready` donor extent map when `ObjectStamp` still
    /// matches under stable-layout assumptions, or a fresh donor probe on cold/non-`Ready`/changed
    /// slots). Always `0` when verification is off, best-effort, or pure-metadata privacy-only
    /// (`EnsurePrivateInode`).
    pub sharing_repairs_verified: u64,
    /// Repairs whose post-repair verification (pre-rename when staged, post-install when direct)
    /// did not establish the required sharing or inode-privacy guarantee.
    pub sharing_verification_unmet: u64,
    /// Exact count of post-repair extent-sharing (`FIEMAP`) verification probes executed (`0`
    /// when disabled, best-effort, pure-metadata `EnsurePrivateInode`, or when already-settled
    /// pairs require no repair).
    pub repair_verification_probes: u64,
}

impl SharingAccounting {
    /// Record one evaluated pairwise sharing or inode-privacy observation and its logical file length.
    pub fn record_observation(&mut self, decision: EqualFileSharingDecision, logical_len: u64) {
        match decision {
            EqualFileSharingDecision::Disabled | EqualFileSharingDecision::NotApplicable => {}
            EqualFileSharingDecision::PrivacyEvaluated { inode, .. } => match inode {
                InodeRelation::SameInode => self.observed_same_inode_files += 1,
                InodeRelation::DistinctMultiplyLinkedInode => {
                    self.observed_linked_target_files += 1
                }
                InodeRelation::DistinctPrivateInode | InodeRelation::Unavailable => {}
            },
            EqualFileSharingDecision::Evaluated {
                observed, action, ..
            } => {
                self.observation_probes += 1;
                match observed.inode {
                    InodeRelation::SameInode => self.observed_same_inode_files += 1,
                    InodeRelation::DistinctMultiplyLinkedInode => {
                        self.observed_linked_target_files += 1
                    }
                    InodeRelation::DistinctPrivateInode | InodeRelation::Unavailable => {}
                }
                match observed.verdict {
                    SharingVerdict::FullyShared { shared_bytes } => {
                        self.observed_fully_shared_files += 1;
                        self.observed_fully_shared_bytes += shared_bytes;
                    }
                    SharingVerdict::NotFullyShared {
                        shared_bytes,
                        unshared_bytes,
                    } => {
                        self.observed_not_fully_shared_files += 1;
                        self.observed_not_fully_shared_shared_bytes += shared_bytes;
                        self.observed_not_fully_shared_unshared_bytes += unshared_bytes;
                    }
                    SharingVerdict::VacuousEmpty => {
                        self.observed_vacuous_files += 1;
                        self.observed_vacuous_empty_files += 1;
                    }
                    SharingVerdict::VacuousSparseHoles => {
                        self.observed_vacuous_files += 1;
                        self.observed_vacuous_sparse_files += 1;
                        self.observed_vacuous_sparse_bytes += logical_len;
                    }
                    SharingVerdict::Unknown(reason) => {
                        self.observed_unknown_files += 1;
                        self.observed_unknown_bytes += logical_len;
                        self.observed_unknown_by_reason.record(reason, logical_len);
                        if action == SharingSlotAction::Keep {
                            self.unknown_kept_files += 1;
                            self.unknown_kept_bytes += logical_len;
                        }
                    }
                }
            }
        }
    }

    /// Fold another [`SharingAccounting`] into `self`.
    pub fn merge_from(&mut self, other: &Self) {
        self.observation_probes += other.observation_probes;
        self.observed_fully_shared_files += other.observed_fully_shared_files;
        self.observed_fully_shared_bytes += other.observed_fully_shared_bytes;
        self.observed_not_fully_shared_files += other.observed_not_fully_shared_files;
        self.observed_not_fully_shared_shared_bytes += other.observed_not_fully_shared_shared_bytes;
        self.observed_not_fully_shared_unshared_bytes +=
            other.observed_not_fully_shared_unshared_bytes;
        self.observed_vacuous_files += other.observed_vacuous_files;
        self.observed_vacuous_empty_files += other.observed_vacuous_empty_files;
        self.observed_vacuous_sparse_files += other.observed_vacuous_sparse_files;
        self.observed_vacuous_sparse_bytes += other.observed_vacuous_sparse_bytes;
        self.observed_unknown_files += other.observed_unknown_files;
        self.observed_unknown_bytes += other.observed_unknown_bytes;
        self.observed_unknown_by_reason
            .merge_from(&other.observed_unknown_by_reason);
        self.unknown_kept_files += other.unknown_kept_files;
        self.unknown_kept_bytes += other.unknown_kept_bytes;
        self.observed_same_inode_files += other.observed_same_inode_files;
        self.observed_linked_target_files += other.observed_linked_target_files;
        self.privacy_renewals_attempted += other.privacy_renewals_attempted;
        self.privacy_renewals_installed += other.privacy_renewals_installed;
        self.sharing_renewals_attempted += other.sharing_renewals_attempted;
        self.sharing_renewals_installed += other.sharing_renewals_installed;
        self.sharing_repairs_verified += other.sharing_repairs_verified;
        self.sharing_verification_unmet += other.sharing_verification_unmet;
        self.repair_verification_probes += other.repair_verification_probes;
    }

    /// Returns `true` when zero probes, observations, or repairs have been recorded.
    pub const fn is_empty(&self) -> bool {
        self.observation_probes == 0
            && self.observed_same_inode_files == 0
            && self.observed_linked_target_files == 0
            && self.privacy_renewals_attempted == 0
            && self.sharing_renewals_attempted == 0
            && self.repair_verification_probes == 0
    }
}

/// Compact internal execution metadata attached to `BoundAction::RenewOwned` when a renewal
/// originates from a sharing or inode-privacy policy decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SharingRenewalPlan {
    pub(crate) privacy_repair: bool,
    pub(crate) sharing_repair: bool,
    pub(crate) require_private_inode: bool,
    pub(crate) require_shared_extents: bool,
    pub(crate) requires_reflink: bool,
    pub(crate) verify_after_install: bool,
    /// When `true`, post-repair verification runs pairwise Btrfs extent verification
    /// (`probe_pair_sharing_verify_repaired`). When `false`, post-repair verification checks
    /// inode privacy strictly from `symlink_metadata` with zero `FIEMAP` syscalls.
    pub(crate) verify_extents: bool,
}

impl SharingRenewalPlan {
    pub(crate) fn from_decision(
        decision: EqualFileSharingDecision,
        sharing_policy: SharingPolicy,
    ) -> Option<Self> {
        match decision {
            EqualFileSharingDecision::PrivacyEvaluated {
                privacy_unsatisfied,
                action: SharingSlotAction::Renew(_),
                ..
            } => match sharing_policy {
                SharingPolicy::Disabled => None,
                SharingPolicy::EnsurePrivateInode => Some(Self {
                    privacy_repair: privacy_unsatisfied,
                    sharing_repair: false,
                    require_private_inode: true,
                    require_shared_extents: false,
                    requires_reflink: false,
                    verify_after_install: true,
                    verify_extents: false,
                }),
                SharingPolicy::BestEffortShared {
                    require_private_inode,
                    ..
                } => Some(Self {
                    privacy_repair: privacy_unsatisfied,
                    sharing_repair: false,
                    require_private_inode,
                    require_shared_extents: false,
                    requires_reflink: true,
                    verify_after_install: false,
                    verify_extents: false,
                }),
                SharingPolicy::VerifyRepairedShared {
                    require_private_inode,
                    on_unknown,
                } => Some(Self {
                    privacy_repair: privacy_unsatisfied,
                    sharing_repair: false,
                    require_private_inode,
                    require_shared_extents: on_unknown == UnknownSharingAction::Renew,
                    requires_reflink: true,
                    verify_after_install: true,
                    verify_extents: true,
                }),
            },
            EqualFileSharingDecision::Evaluated {
                observed,
                privacy_unsatisfied,
                action: SharingSlotAction::Renew(_),
            } => {
                let (require_private_inode, on_unknown, verify_after_install) = match sharing_policy
                {
                    SharingPolicy::Disabled => return None,
                    SharingPolicy::EnsurePrivateInode => {
                        return Some(Self {
                            privacy_repair: privacy_unsatisfied,
                            sharing_repair: false,
                            require_private_inode: true,
                            require_shared_extents: false,
                            requires_reflink: false,
                            verify_after_install: true,
                            verify_extents: false,
                        });
                    }
                    SharingPolicy::BestEffortShared {
                        require_private_inode,
                        on_unknown,
                    } => (require_private_inode, on_unknown, false),
                    SharingPolicy::VerifyRepairedShared {
                        require_private_inode,
                        on_unknown,
                    } => (require_private_inode, on_unknown, true),
                };
                let sharing_repair =
                    matches!(observed.verdict, SharingVerdict::NotFullyShared { .. })
                        || (matches!(observed.verdict, SharingVerdict::Unknown(_))
                            && on_unknown == UnknownSharingAction::Renew);
                let require_shared_extents =
                    !matches!(observed.verdict, SharingVerdict::Unknown(_))
                        || on_unknown == UnknownSharingAction::Renew;
                Some(Self {
                    privacy_repair: privacy_unsatisfied,
                    sharing_repair,
                    require_private_inode,
                    require_shared_extents,
                    requires_reflink: true,
                    verify_after_install,
                    verify_extents: verify_after_install,
                })
            }
            EqualFileSharingDecision::Disabled
            | EqualFileSharingDecision::NotApplicable
            | EqualFileSharingDecision::PrivacyEvaluated {
                action: SharingSlotAction::Keep,
                ..
            }
            | EqualFileSharingDecision::Evaluated {
                action: SharingSlotAction::Keep,
                ..
            } => None,
        }
    }
}

/// Soft, low-obligation fail-fast policy on the streaming pull loop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailPolicy {
    /// Independent lane completion: failed lane unwinds postorder via `Step::Cleanup`;
    /// healthy peer lanes finish normally.
    #[default]
    ContinueOtherLanes,
    /// Soft fail-fast: calls `walker.abort_all()` at group/finish/cleanup boundaries on
    /// any observation, route, preparation, application, or finalization error;
    /// zero cross-thread cancellation machinery.
    SoftFailFast,
}

/// Strategy for overwriting an existing changed or renewed leaf.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplaceMode {
    /// Lean happy path: unlink/recreate + clone/copy directly at final path without
    /// per-file staging arena or rename overhead.
    #[default]
    DirectReplace,
    /// Opt-in atomic replace: stage in a private sibling slot and atomically rename,
    /// preserving the old leaf untouched if clone/copy fails.
    AtomicStagedReplace,
}

/// Publication strategy for creating absent directory roots (`CreateDir` or absent
/// lane root). Completely orthogonal to [`CopyPolicy`] (`ReflinkRequired`,
/// `ReflinkOrCopy`, `Copy`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PublicationPolicy {
    /// Direct visible creation at final relative paths (`O_CREAT | O_EXCL` leaves,
    /// normal owner-writable directories created directly with target mode without
    /// unnecessary `0700` `chmod` churn; genuinely read-only donor dirs like `0550`
    /// start owner-writable and finalize on postorder `Step::Finish`).
    #[default]
    VisibleDirect,
    /// Prefer atomic two-tier private root publication (Tier 1 `0700` sibling or
    /// Tier 2 `0700` wrapper + verified `atomic_noreplace_rename`) when preconditions
    /// hold; select fast [`Self::VisibleDirect`] BEFORE starting that root when
    /// ineligible. Never `chmod` the parent and never retry visibly after a failed
    /// publication attempt.
    PreferPrivate,
    /// Require atomic two-tier private root publication (Tier 1 or Tier 2 + verified
    /// `atomic_noreplace_rename`); refuse BEFORE creating any stage or mutating the
    /// parent if preconditions do not hold.
    RequirePrivate,
}

/// Strategy for creating an absent `CreateDir` subtree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreateMode {
    /// Inherit the lane's [`ScopeOptions::publication`](super::ScopeOptions::publication) policy.
    #[default]
    Default,
    /// Direct visible creation at final relative paths (`O_CREAT | O_EXCL` leaves,
    /// normal owner-writable directories created directly with target mode without
    /// unnecessary `0700` `chmod` churn; genuinely read-only donor dirs like `0550`
    /// start owner-writable and finalize on postorder `Step::Finish`).
    ///
    /// Always stays visible even when `ScopeOptions::publication` is `PreferPrivate`
    /// or `RequirePrivate`.
    VisibleDirect,
    /// Optional two-tier private root publication preferring private placement and
    /// falling back pre-start to fast [`Self::VisibleDirect`] when ineligible
    /// (equivalent to [`PublicationPolicy::PreferPrivate`]).
    PrivateStaged,
    /// Require two-tier private root publication; refuse pre-start when ineligible
    /// (equivalent to [`PublicationPolicy::RequirePrivate`]).
    RequirePrivate,
}

impl From<PublicationPolicy> for CreateMode {
    fn from(policy: PublicationPolicy) -> Self {
        match policy {
            PublicationPolicy::VisibleDirect => Self::VisibleDirect,
            PublicationPolicy::PreferPrivate => Self::PrivateStaged,
            PublicationPolicy::RequirePrivate => Self::RequirePrivate,
        }
    }
}

impl CreateMode {
    /// Explicit [`PublicationPolicy`] override carried by this [`CreateMode`], or
    /// `None` for [`Self::Default`] (which inherits [`ScopeOptions::publication`](super::ScopeOptions::publication)).
    pub const fn explicit_publication_policy(self) -> Option<PublicationPolicy> {
        match self {
            Self::Default => None,
            Self::VisibleDirect => Some(PublicationPolicy::VisibleDirect),
            Self::PrivateStaged => Some(PublicationPolicy::PreferPrivate),
            Self::RequirePrivate => Some(PublicationPolicy::RequirePrivate),
        }
    }

    /// Resolve this [`CreateMode`] against the lane's [`ScopeOptions::publication`](super::ScopeOptions::publication) default.
    pub const fn resolve_publication_policy(
        self,
        scope_default: PublicationPolicy,
    ) -> PublicationPolicy {
        match self {
            Self::Default => scope_default,
            Self::VisibleDirect => PublicationPolicy::VisibleDirect,
            Self::PrivateStaged => PublicationPolicy::PreferPrivate,
            Self::RequirePrivate => PublicationPolicy::RequirePrivate,
        }
    }

    /// Equivalent [`PublicationPolicy`] assuming default [`PublicationPolicy::VisibleDirect`] scope options.
    pub const fn publication_policy(self) -> PublicationPolicy {
        self.resolve_publication_policy(PublicationPolicy::VisibleDirect)
    }
}

/// Structured cause category carried by [`EffectError`] across the live execution path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectErrorKind {
    /// Filesystem I/O failure with typed [`io::ErrorKind`] and optional raw OS code.
    Io {
        kind: io::ErrorKind,
        raw_os_error: Option<i32>,
    },
    /// Policy explicitly refused the entry or transition (e.g. `Collapse` veto or guard refusal).
    Refused,
    /// Unsupported entry kind, comparison verdict (`Unsupported` / `Unresolved` / `NotAssessed`),
    /// or unsupported platform primitive.
    Unsupported,
    /// Exclusive creation or publication destination already exists (`EEXIST` collider).
    Collision,
    /// Policy selected an illegal action for an observed slot (e.g. wrong kind, duplicate slot,
    /// `NotRequested` deletion, or missing slot selection).
    InvalidChoice,
    /// Deterministic injected test fault.
    InjectedFault,
    /// Uncategorized failure.
    Other,
}

impl EffectErrorKind {
    /// Stable machine-readable category tag for cold-path failure receipts.
    pub const fn category_str(&self) -> &'static str {
        match self {
            Self::Io { .. } => "io",
            Self::Refused => "refused",
            Self::Unsupported => "unsupported",
            Self::Collision => "collision",
            Self::InvalidChoice => "invalid_choice",
            Self::InjectedFault => "injected_fault",
            Self::Other => "other",
        }
    }

    /// Underlying raw OS error code when this category is [`Self::Io`].
    pub const fn raw_os_error(&self) -> Option<i32> {
        match self {
            Self::Io { raw_os_error, .. } => *raw_os_error,
            _ => None,
        }
    }
}

/// Which filesystem side an [`EffectError`] occurred on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureSide {
    /// Error occurred while accessing, reading, or validating the donor (source) side.
    Donor,
    /// Error occurred while mutating, publishing, or cleaning up the target side.
    #[default]
    Target,
}

impl FailureSide {
    /// Stable machine-readable side label (`"donor"` or `"target"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Donor => "donor",
            Self::Target => "target",
        }
    }
}

/// Disposition of the affected target name when an [`EffectError`] occurred.
///
/// Built only on the cold error path (zero hot-path overhead).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureDisposition {
    /// Failure occurred before retiring any pre-existing target entry (for example:
    /// donor-open failure, selection refusal, staged preparation failure, or preflight
    /// refusal). Any pre-existing target entry at this coordinate remains intact.
    #[default]
    PreRetirement,
    /// A pre-existing target entry was retired/removed and installing its replacement
    /// failed (for example: late copy/clone/xattr/mtime/postcheck failure on
    /// `DirectReplace`, `Collapse` installation failure after subtree removal, or
    /// `Expand` rename failure after unlinking the old leaf). The affected name is
    /// absent or incomplete and was not counted as installed.
    RetiredUnfilled,
    /// Direct replacement physically installed the new target file (credited in `progress`,
    /// `visible_completed`, and `sharing_renewals_installed`), followed by a strict post-install
    /// verification check that did not establish the required sharing/privacy guarantee.
    InstalledVerificationUnmet,
    /// Visible publication succeeded and completed progress was credited, followed by
    /// a secondary cleanup or permission-restoration failure (for example: Tier 2
    /// wrapper `rmdir` failure after `atomic_noreplace_rename`, or post-write mode
    /// restoration failure).
    PublishedCleanupFailed,
}

impl FailureDisposition {
    /// Stable machine-readable disposition label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PreRetirement => "pre_retirement",
            Self::RetiredUnfilled => "retired_unfilled",
            Self::InstalledVerificationUnmet => "installed_verification_unmet",
            Self::PublishedCleanupFailed => "published_cleanup_failed",
        }
    }
}

/// Typed error raised while lowering or executing streaming effects for one lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectError {
    pub kind: EffectErrorKind,
    pub stage: &'static str,
    pub relative: PathBuf,
    pub message: String,
    pub side: FailureSide,
    pub disposition: FailureDisposition,
    /// Secondary cleanup or permission-restoration errors encountered while unwinding
    /// this effect before returning to the streaming driver (empty in the common case).
    pub secondary: Vec<EffectError>,
}

impl EffectError {
    pub fn new(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self::with_kind(EffectErrorKind::Other, stage, relative, message)
    }

    pub fn with_kind(
        kind: EffectErrorKind,
        stage: &'static str,
        relative: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            stage,
            relative: relative.into(),
            message: message.into(),
            side: FailureSide::Target,
            disposition: FailureDisposition::PreRetirement,
            secondary: Vec::new(),
        }
    }

    pub fn with_side(mut self, side: FailureSide) -> Self {
        self.side = side;
        self
    }

    pub fn on_donor(self) -> Self {
        self.with_side(FailureSide::Donor)
    }

    pub fn with_disposition(mut self, disposition: FailureDisposition) -> Self {
        self.disposition = disposition;
        self
    }

    pub fn push_secondary(&mut self, err: EffectError) {
        self.secondary.push(err);
    }

    pub fn with_secondary(mut self, err: EffectError) -> Self {
        self.secondary.push(err);
        self
    }

    pub fn refused(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self::with_kind(EffectErrorKind::Refused, stage, relative, message)
    }

    pub fn unsupported(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self::with_kind(EffectErrorKind::Unsupported, stage, relative, message)
    }

    pub fn collision(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self::with_kind(EffectErrorKind::Collision, stage, relative, message)
    }

    pub fn invalid_choice(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self::with_kind(EffectErrorKind::InvalidChoice, stage, relative, message)
    }

    pub fn injected(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        message: impl Into<String>,
    ) -> Self {
        Self::with_kind(EffectErrorKind::InjectedFault, stage, relative, message)
    }

    pub fn from_inspect(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        err: &InspectError,
    ) -> Self {
        let kind = match err {
            InspectError::Io { source, .. } => EffectErrorKind::Io {
                kind: source.kind(),
                raw_os_error: source.raw_os_error(),
            },
            InspectError::Refused { .. } => EffectErrorKind::Refused,
            InspectError::UnsupportedEntry { .. } | InspectError::NotDirectory { .. } => {
                EffectErrorKind::Unsupported
            }
        };
        Self::with_kind(kind, stage, relative, err.to_string())
    }

    /// Construct a typed [`EffectError`] from a [`PairProbeError`], preserving whether the
    /// failure occurred on the donor ([`Side::Original`] -> [`FailureSide::Donor`]) or target
    /// ([`Side::Target`] -> [`FailureSide::Target`]) side without path-prefix heuristics.
    pub fn from_pair_probe(
        stage: &'static str,
        relative: impl Into<PathBuf>,
        err: &PairProbeError,
    ) -> Self {
        let base = Self::from_inspect(stage, relative, err.error());
        match err.side() {
            Side::Original => base.on_donor(),
            Side::Target => base,
        }
    }

    pub fn from_io(stage: &'static str, relative: impl Into<PathBuf>, err: &io::Error) -> Self {
        let kind = if err.kind() == io::ErrorKind::AlreadyExists
            && matches!(
                stage,
                "create_file_excl"
                    | "reflink_file"
                    | "mkdir"
                    | "create_symlink"
                    | "publish_private_noreplace"
            ) {
            EffectErrorKind::Collision
        } else {
            EffectErrorKind::Io {
                kind: err.kind(),
                raw_os_error: err.raw_os_error(),
            }
        };
        Self::with_kind(kind, stage, relative, err.to_string())
    }

    pub fn into_lane_error(self) -> LaneError {
        let message = match self.disposition {
            FailureDisposition::PreRetirement => self.message,
            FailureDisposition::RetiredUnfilled => {
                format!(
                    "old target retired, installation incomplete: {}",
                    self.message
                )
            }
            FailureDisposition::InstalledVerificationUnmet => {
                format!("installed, verification unmet: {}", self.message)
            }
            FailureDisposition::PublishedCleanupFailed => {
                format!("published, cleanup failed: {}", self.message)
            }
        };
        LaneError::new(self.stage, self.relative, message)
    }
}

impl std::fmt::Display for EffectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.disposition {
            FailureDisposition::PreRetirement => {
                write!(f, "{} {:?}: {}", self.stage, self.relative, self.message)
            }
            FailureDisposition::RetiredUnfilled => {
                write!(
                    f,
                    "{} {:?} [old target retired, installation incomplete]: {}",
                    self.stage, self.relative, self.message
                )
            }
            FailureDisposition::InstalledVerificationUnmet => {
                write!(
                    f,
                    "{} {:?} [installed, verification unmet]: {}",
                    self.stage, self.relative, self.message
                )
            }
            FailureDisposition::PublishedCleanupFailed => {
                write!(
                    f,
                    "{} {:?} [published, cleanup failed]: {}",
                    self.stage, self.relative, self.message
                )
            }
        }
    }
}

impl std::error::Error for EffectError {}

/// Execution payload for installing or replacing a regular file or symlink leaf.
/// Derived strictly from the live observed donor slot inside [`SelectionBuilder`].
#[derive(Clone, Debug)]
pub(crate) enum LeafPayload {
    File {
        source_abs: PathBuf,
        metadata: Arc<Metadata>,
        xattrs: Option<Box<DesiredXattrs>>,
    },
    Symlink {
        link_target: PathBuf,
        metadata: Option<Arc<Metadata>>,
        xattrs: Option<Box<DesiredXattrs>>,
    },
}

/// Private crate-only bound action produced strictly by [`SelectionBuilder`] after
/// validating slot shapes, legal sides, and required facts against the live observation.
#[derive(Clone, Debug)]
pub(crate) enum BoundAction<C> {
    CreateLeaf {
        payload: LeafPayload,
    },
    ReplaceLeaf {
        mode: ReplaceMode,
        payload: LeafPayload,
        old_kind: Kind,
    },
    RenewOwned {
        mode: ReplaceMode,
        payload: LeafPayload,
        old_kind: Kind,
        #[allow(dead_code)]
        reason: &'static str,
        sharing_plan: Option<SharingRenewalPlan>,
    },
    ConformMetadata {
        executable: bool,
        target_metadata: Arc<Metadata>,
    },
    ConformXattrs {
        namespace: XattrNamespace,
        policy: XattrSyncPolicy,
        desired: Arc<XattrSet>,
    },
    RemoveLeaf {
        old_kind: Kind,
    },
    TraverseDir {
        sides: Sides,
        child_context: C,
    },
    KeepDir {
        sides: Sides,
        child_context: C,
        desired_mode: Option<u32>,
        desired_xattrs: Option<Box<DesiredXattrs>>,
    },
    CreateDir {
        mode: CreateMode,
        desired_mode: u32,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        sides: Sides,
        child_context: C,
    },
    CreateRouteIfNeeded {
        sides: Sides,
        child_context: C,
    },
    CreateIfNeeded {
        desired_mode: u32,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        sides: Sides,
        child_context: C,
    },
    RemoveDir {
        sides: Sides,
        child_context: C,
    },
    Expand {
        desired_mode: u32,
        desired_xattrs: Option<Box<DesiredXattrs>>,
        sides: Sides,
        child_context: C,
        old_kind: Kind,
    },
    Collapse {
        payload: LeafPayload,
        child_context: C,
    },
}

impl<C> BoundAction<C> {
    /// Project this live bound action to its copy-cheap [`PlannedAction`] tag
    /// without allocating a second vector.
    #[inline]
    pub(crate) fn planned_action(&self) -> PlannedAction {
        match self {
            Self::CreateLeaf { .. } => PlannedAction::CreateLeaf,
            Self::ReplaceLeaf { mode, .. } => PlannedAction::ReplaceLeaf(*mode),
            Self::RenewOwned { mode, reason, .. } => PlannedAction::RenewOwned {
                mode: *mode,
                reason,
            },
            Self::ConformMetadata { executable, .. } => PlannedAction::ConformMetadata {
                executable: *executable,
            },
            Self::ConformXattrs { namespace, .. } => PlannedAction::ConformXattrs(*namespace),
            Self::RemoveLeaf { .. } => PlannedAction::RemoveLeaf,
            Self::TraverseDir { .. } => PlannedAction::TraverseDir,
            Self::KeepDir {
                desired_mode,
                desired_xattrs,
                ..
            } => PlannedAction::KeepDir {
                desired_mode: *desired_mode,
                conform_xattrs: desired_xattrs.as_deref().and_then(|d| d.policy.namespace()),
            },
            Self::CreateDir { mode, .. } => PlannedAction::CreateDir(*mode),
            Self::CreateRouteIfNeeded { .. } => PlannedAction::CreateRouteIfNeeded,
            Self::CreateIfNeeded { desired_xattrs, .. } => PlannedAction::CreateIfNeeded {
                copy_xattrs: desired_xattrs.as_deref().and_then(|d| d.policy.namespace()),
            },
            Self::RemoveDir { .. } => PlannedAction::RemoveDir,
            Self::Expand { .. } => PlannedAction::Expand,
            Self::Collapse { .. } => PlannedAction::Collapse,
        }
    }
}

/// One validated non-`Keep` slot operation referencing the live `ObservedLane` by `slot_idx`
/// (zero basename / relative-path clones!).
#[derive(Clone, Debug)]
pub(crate) struct BoundSlotOp<C> {
    pub(crate) slot_idx: usize,
    pub(crate) action: BoundAction<C>,
}

/// Private single-use sealed batch emitted by [`SelectionBuilder::seal`] BEFORE the first
/// filesystem write of the lane executes.
#[derive(Clone, Debug)]
pub(crate) struct SealedLaneSelection<C> {
    pub(crate) ops: Vec<BoundSlotOp<C>>,
    pub(crate) kept_leaves: usize,
    pub(crate) kept_retained: u64,
    pub(crate) sharing_accounting: Option<Box<SharingAccounting>>,
}

impl<C> SealedLaneSelection<C> {
    /// Lend a zero-allocation iterator of `(slot_idx, PlannedAction)` directly over the
    /// live sealed `BoundSlotOp`s (zero second `Vec<(usize, PlannedAction)>` allocation!).
    #[inline]
    pub(crate) fn planned_actions(
        &self,
    ) -> impl ExactSizeIterator<Item = (usize, PlannedAction)> + '_ {
        self.ops
            .iter()
            .map(|op| (op.slot_idx, op.action.planned_action()))
    }
}

/// Compact internal selection receipt folded directly from a live borrowed `ObservedLane`
/// and [`SealedLaneSelection::planned_actions`] BEFORE any filesystem writes execute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SelectionReceipt {
    pub(crate) planned: u64,
    pub(crate) deviated: u64,
    pub(crate) retained: u64,
    pub(crate) excluded: u64,
}

impl SelectionReceipt {
    pub(crate) fn from_sealed<C>(
        obs: &ObservedLane<'_, C>,
        sealed: &SealedLaneSelection<C>,
    ) -> Self {
        let mut receipt = Self {
            planned: 0,
            deviated: 0,
            retained: sealed.kept_retained,
            excluded: obs.pruned_names() as u64,
        };
        for (slot_idx, action) in sealed.planned_actions() {
            match action {
                PlannedAction::CreateLeaf
                | PlannedAction::RemoveLeaf
                | PlannedAction::CreateDir(_)
                | PlannedAction::RemoveDir
                | PlannedAction::Expand
                | PlannedAction::Collapse => {
                    receipt.planned += 1;
                }
                PlannedAction::ReplaceLeaf(_) => {
                    receipt.planned += 1;
                    if obs.entry_summary(slot_idx).comparison != Comparison::Different {
                        receipt.deviated += 1;
                    }
                }
                PlannedAction::RenewOwned { .. } => {
                    receipt.planned += 1;
                    receipt.deviated += 1;
                }
                // `CreateIfNeeded` / `CreateRouteIfNeeded` are credited once on their owning
                // `LazyAncestor` coordinate only when descendant work actually attempts/performs
                // materialization.
                PlannedAction::CreateIfNeeded { .. }
                | PlannedAction::CreateRouteIfNeeded
                | PlannedAction::TraverseDir
                | PlannedAction::KeepDir { .. }
                | PlannedAction::ConformMetadata { .. }
                | PlannedAction::ConformXattrs(_) => {}
            }
        }
        receipt
    }
}

/// Read-only planned action returned by [`SelectionBuilder::preview`] for one non-`Keep` slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlannedAction {
    CreateLeaf,
    ReplaceLeaf(ReplaceMode),
    RenewOwned {
        mode: ReplaceMode,
        reason: &'static str,
    },
    ConformMetadata {
        executable: bool,
    },
    ConformXattrs(XattrNamespace),
    RemoveLeaf,
    /// Traverse an existing target directory strictly as a routing ancestor without
    /// managing its permissions or extended attributes (zero attribute/xattr acquisition).
    TraverseDir,
    /// Retain and descend into a selected existing target directory, managing explicit
    /// `desired_mode` and/or extended attributes (`conform_xattrs`) when enabled.
    KeepDir {
        desired_mode: Option<u32>,
        conform_xattrs: Option<XattrNamespace>,
    },
    CreateDir(CreateMode),
    /// Lazily create a missing routing-only ancestor directory only when a descendant
    /// writes, without managing donor permissions or extended attributes (zero
    /// attribute/xattr acquisition).
    CreateRouteIfNeeded,
    /// Lazily create a missing managed conditional ancestor directory only when a
    /// descendant writes, inheriting donor permissions and (when `copy_xattrs` is `Some`)
    /// donor extended attributes.
    CreateIfNeeded {
        copy_xattrs: Option<XattrNamespace>,
    },
    RemoveDir,
    Expand,
    Collapse,
}

/// Legal child directory descent planned by [`SelectionBuilder::preview`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedDescent<C> {
    pub slot_idx: usize,
    pub sides: Sides,
    pub context: C,
}

/// Sealed, validated read-only preview of one observed lane produced by [`SelectionBuilder::preview`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanePreview<C> {
    pub ops: Vec<(usize, PlannedAction)>,
    pub kept_leaves: usize,
    pub descents: Vec<PlannedDescent<C>>,
    /// Pre-mutation sharing policy validation status recorded during preview
    /// ([`SharingValidation::ConditionalCopyPolicy`] when [`SharingPolicy::VerifyRepairedShared`] was
    /// previewed without an execution [`CopyPolicy`]).
    pub sharing_validation: SharingValidation,
    /// Structured pairwise sharing observations collected during preview (`None` when disabled
    /// or when no equal regular files were probed).
    pub sharing: Option<Box<SharingAccounting>>,
}

enum SlotSeen {
    Inline(u64),
    Heap(Vec<u64>),
}

impl SlotSeen {
    fn new(len: usize) -> Self {
        if len <= 64 {
            Self::Inline(0)
        } else {
            Self::Heap(vec![0u64; len.div_ceil(64)])
        }
    }

    #[inline]
    fn is_set(&self, idx: usize) -> bool {
        match self {
            Self::Inline(bits) => (*bits & (1u64 << idx)) != 0,
            Self::Heap(words) => (words[idx / 64] & (1u64 << (idx % 64))) != 0,
        }
    }

    #[inline]
    fn mark(&mut self, idx: usize) -> bool {
        match self {
            Self::Inline(bits) => {
                let mask = 1u64 << idx;
                if (*bits & mask) != 0 {
                    return false;
                }
                *bits |= mask;
                true
            }
            Self::Heap(words) => {
                let word = &mut words[idx / 64];
                let mask = 1u64 << (idx % 64);
                if (*word & mask) != 0 {
                    return false;
                }
                *word |= mask;
                true
            }
        }
    }
}

/// Borrowed slot-indexed builder scoped to ONE live [`EnrichableLane`].
///
/// Policies inspect observed slots through `SelectionBuilder` and select legal actions by
/// `slot_idx`. Names, relative paths, physical donor sources, old target shapes, comparisons,
/// and legal traversal sides are derived strictly from the live slot. Settled `keep()` leaves
/// incur ZERO heap allocations.
pub struct SelectionBuilder<'a, C> {
    lane: EnrichableLane<'a, C>,
    seen: SlotSeen,
    selected_count: usize,
    kept_leaves: usize,
    kept_retained: u64,
    preview_mode: bool,
    xattr_policy: XattrSyncPolicy,
    copy_policy: Option<CopyPolicy>,
    sharing_validation: SharingValidation,
    sharing_accounting: Option<Box<SharingAccounting>>,
    ops: Vec<BoundSlotOp<C>>,
    preview_ops: Vec<(usize, PlannedAction)>,
    preview_descents: Vec<PlannedDescent<C>>,
}

impl<'a, C> SelectionBuilder<'a, C> {
    pub(crate) fn new_with_options(
        lane: EnrichableLane<'a, C>,
        xattr_policy: XattrSyncPolicy,
        copy_policy: CopyPolicy,
    ) -> Self {
        let len = lane.len();
        Self {
            lane,
            seen: SlotSeen::new(len),
            selected_count: 0,
            kept_leaves: 0,
            kept_retained: 0,
            preview_mode: false,
            xattr_policy,
            copy_policy: Some(copy_policy),
            sharing_validation: SharingValidation::Disabled,
            sharing_accounting: None,
            ops: Vec::new(),
            preview_ops: Vec::new(),
            preview_descents: Vec::new(),
        }
    }

    /// Run `policy.select(&mut builder)` and full sealing validation strictly read-only,
    /// skipping execution-only donor/target payload enrichment (`lstat`/`read_link`) while
    /// preserving every slot-bound invariant, directory xattr conformance check, and legal
    /// descent rule.
    ///
    /// Callers that configure [`XattrSyncPolicy`] or [`CopyPolicy`] via
    /// [`ScopeOptions`](super::ScopeOptions) rather than inside `policy` itself should call
    /// [`Self::preview_with_options`] so preview evaluates the exact same policies as live
    /// execution. When [`SharingPolicy::VerifyRepairedShared`] is previewed without an execution
    /// [`CopyPolicy`], [`LanePreview::sharing_validation`] records
    /// [`SharingValidation::ConditionalCopyPolicy`].
    pub fn preview<E: EffectPolicy<C>>(
        lane: EnrichableLane<'a, C>,
        policy: &E,
    ) -> Result<LanePreview<C>, EffectError> {
        Self::preview_with_options(lane, policy, XattrSyncPolicy::Disabled, None)
    }

    /// Run [`Self::preview`] with explicit initial [`XattrSyncPolicy`] and optional
    /// [`CopyPolicy`], matching live [`SyncStream`](super::SyncStream) option binding so
    /// managed directory xattr conformance and copy-policy checks are reflected identically
    /// in preview.
    pub fn preview_with_options<E: EffectPolicy<C>>(
        lane: EnrichableLane<'a, C>,
        policy: &E,
        xattr_policy: XattrSyncPolicy,
        copy_policy: Option<CopyPolicy>,
    ) -> Result<LanePreview<C>, EffectError> {
        let len = lane.len();
        let mut builder = Self {
            lane,
            seen: SlotSeen::new(len),
            selected_count: 0,
            kept_leaves: 0,
            kept_retained: 0,
            preview_mode: true,
            xattr_policy,
            copy_policy,
            sharing_validation: SharingValidation::Disabled,
            sharing_accounting: None,
            ops: Vec::new(),
            preview_ops: Vec::new(),
            preview_descents: Vec::new(),
        };
        policy.select(&mut builder)?;
        builder.validate_exhaustive()?;
        Ok(LanePreview {
            ops: builder.preview_ops,
            kept_leaves: builder.kept_leaves,
            descents: builder.preview_descents,
            sharing_validation: builder.sharing_validation,
            sharing: builder.sharing_accounting,
        })
    }

    /// Record one evaluated [`EqualFileSharingDecision`] and its logical file length into
    /// this lane's structured [`SharingAccounting`] (no-op with zero allocations for
    /// [`EqualFileSharingDecision::Disabled`], [`EqualFileSharingDecision::NotApplicable`], and
    /// already-private [`EqualFileSharingDecision::PrivacyEvaluated`] observations).
    pub fn record_sharing_observation(
        &mut self,
        decision: EqualFileSharingDecision,
        logical_len: u64,
    ) {
        let should_record = matches!(
            decision,
            EqualFileSharingDecision::Evaluated { .. }
                | EqualFileSharingDecision::PrivacyEvaluated {
                    inode: InodeRelation::SameInode | InodeRelation::DistinctMultiplyLinkedInode,
                    ..
                }
        );
        if should_record {
            self.sharing_accounting
                .get_or_insert_with(Default::default)
                .record_observation(decision, logical_len);
        }
    }

    fn slot_logical_len(&self, slot_idx: usize) -> u64 {
        let entry = self.entry(slot_idx);
        match entry.source {
            SourceObservation::Observed(Some(s)) => s.attributes.present().map(|m| m.len()),
            _ => None,
        }
        .or_else(|| {
            entry
                .target
                .and_then(|t| t.attributes.present())
                .map(|m| m.len())
        })
        .unwrap_or(0)
    }

    /// Validate `sharing_policy` against `renew_equal_files`, this lane's configured
    /// [`CopyPolicy`], and platform backend availability, folding the resulting
    /// [`SharingValidation`] monotonically into preview output
    /// ([`LanePreview::sharing_validation`]: `ConditionalCopyPolicy` dominates `Ready`, which
    /// dominates `Disabled`) while returning this individual call's validation status.
    pub fn validate_sharing_policy(
        &mut self,
        sharing_policy: SharingPolicy,
        renew_equal_files: bool,
    ) -> Result<SharingValidation, EffectError> {
        let status = validate_sharing_policy(
            sharing_policy,
            renew_equal_files,
            self.copy_policy,
            self.lane.relative(),
        )?;
        self.sharing_validation = self.sharing_validation.merge(status);
        Ok(status)
    }

    /// Atomically evaluate [`SharingPolicy`] on a `Comparison::Equal` slot and, if renewal is
    /// required, immediately claim `slot_idx` and bind `RenewOwned` with its
    /// `SharingRenewalPlan` in one step.
    ///
    /// - Rejects out-of-bounds or already-claimed `slot_idx` with [`EffectErrorKind::InvalidChoice`]
    ///   BEFORE probing or mutating [`SharingAccounting`], so calling this method a second time on
    ///   a claimed slot (even with [`SharingPolicy::Disabled`] or
    ///   [`SharingPolicy::EnsurePrivateInode`]) fails cleanly without cancelling verification or
    ///   perturbing accounting.
    /// - Performs ZERO block-map probes when `sharing_policy == SharingPolicy::Disabled`, when
    ///   `sharing_policy == SharingPolicy::EnsurePrivateInode`, or when `slot_idx` is not a paired
    ///   regular file.
    /// - Enforces [`CopyPolicy::ReflinkRequired`] (for extent-sharing policies) and platform
    ///   backend availability even if the caller did not call `validate_sharing_policy`.
    /// - When `require_private_inode` is `true`, inspects inode privacy strictly from `Metadata`
    ///   FIRST (independent of file length) so unequal-length hardlinked targets under custom
    ///   `mtime`-only recipes can never silently slip past as `NotApplicable`.
    /// - When the returned [`EqualFileSharingDecision`] has `renew_reason().is_some()`, this
    ///   method has ALREADY claimed `slot_idx` and enqueued `RenewOwned` with its bound
    ///   verification/accounting plan; the caller must NOT call `keep()`, `renew_owned()`,
    ///   `conform_xattrs()`, or `select_equal_file_sharing()` again on `slot_idx`.
    /// - When `renew_reason().is_none()` (`Disabled`, `NotApplicable`, or
    ///   [`SharingSlotAction::Keep`]), `slot_idx` remains unclaimed so the caller can decide
    ///   whether to `keep(slot_idx)` or `conform_xattrs(slot_idx, ns)`.
    /// - For pure read-only audit without binding a renewal obligation, use
    ///   [`Self::probe_pair_sharing`] or [`Self::classify_pair_inode_relation`] with
    ///   [`evaluate_pair_sharing`] / [`evaluate_inode_privacy`].
    pub fn select_equal_file_sharing(
        &mut self,
        slot_idx: usize,
        sharing_policy: SharingPolicy,
        replace_mode: ReplaceMode,
    ) -> Result<EqualFileSharingDecision, EffectError> {
        let len = self.lane.len();
        if slot_idx >= len {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.relative(),
                format!("slot index {slot_idx} out of bounds (len={len})"),
            ));
        }
        if self.seen.is_set(slot_idx) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "slot already selected",
            ));
        }
        let validation = validate_sharing_policy(
            sharing_policy,
            false,
            self.copy_policy,
            self.entry(slot_idx).rel,
        )?;
        self.sharing_validation = self.sharing_validation.merge(validation);
        if sharing_policy == SharingPolicy::Disabled {
            return Ok(EqualFileSharingDecision::Disabled);
        }

        let summary = self.entry_summary(slot_idx);
        let is_paired_file = matches!(
            (summary.source_kind, summary.target_kind),
            (
                SourceObservation::Observed(Available::Present(Kind::File)),
                Available::Present(Kind::File)
            )
        );
        if !is_paired_file {
            return Ok(EqualFileSharingDecision::NotApplicable);
        }

        let decision = if sharing_policy == SharingPolicy::EnsurePrivateInode {
            // Pure-metadata, zero-FIEMAP privacy-only mode (`EnsurePrivateInode`).
            let Some(inode) = self.classify_pair_inode_relation(slot_idx)? else {
                return Ok(EqualFileSharingDecision::NotApplicable);
            };
            evaluate_inode_privacy(inode, self.entry(slot_idx).rel)?
        } else {
            // Extent-sharing modes (`BestEffortShared` / `VerifyRepairedShared`): check inode
            // privacy from Metadata FIRST (independent of file length) so an unequal-length
            // hardlinked target under a custom `mtime`-only recipe can never bypass
            // `require_private_inode: true`.
            let metadata_inode = if sharing_policy.require_private_inode() {
                self.classify_pair_inode_relation(slot_idx)?
            } else {
                None
            };

            match self.probe_pair_sharing(slot_idx)? {
                Some(pair) => {
                    evaluate_pair_sharing(pair, sharing_policy, self.entry(slot_idx).rel)?
                }
                None => {
                    if let Some(inode) = metadata_inode
                        && inode != InodeRelation::DistinctPrivateInode
                    {
                        evaluate_inode_privacy(inode, self.entry(slot_idx).rel)?
                    } else {
                        return Ok(EqualFileSharingDecision::NotApplicable);
                    }
                }
            }
        };

        let logical_len = self.slot_logical_len(slot_idx);
        self.record_sharing_observation(decision, logical_len);
        if let Some(reason) = decision.renew_reason() {
            let plan = SharingRenewalPlan::from_decision(decision, sharing_policy);
            self.renew_owned_with_sharing_plan(slot_idx, replace_mode, reason, plan)?;
        }
        Ok(decision)
    }

    #[inline]
    pub fn xattr_policy(&self) -> XattrSyncPolicy {
        self.xattr_policy
    }

    #[inline]
    pub fn set_xattr_policy(&mut self, policy: XattrSyncPolicy) {
        self.xattr_policy = policy;
    }

    /// Configured lane [`CopyPolicy`] for live streaming sync (`None` in read-only [`Self::preview`]).
    #[inline]
    pub fn copy_policy(&self) -> Option<CopyPolicy> {
        self.copy_policy
    }

    pub fn lane(&self) -> usize {
        self.lane.lane()
    }

    pub fn relative(&self) -> &Path {
        self.lane.relative()
    }

    pub fn sides(&self) -> Sides {
        self.lane.sides()
    }

    pub fn context(&self) -> &C {
        self.lane.context()
    }

    pub fn len(&self) -> usize {
        self.lane.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lane.is_empty()
    }

    pub fn entry_summary(&self, slot_idx: usize) -> EntrySummary {
        self.lane.entry_summary(slot_idx)
    }

    pub fn entry(&self, slot_idx: usize) -> EntryView<'_> {
        self.lane.entry(slot_idx)
    }

    pub fn default_descent(&self, slot_idx: usize) -> Option<&ChildDescent<C>> {
        self.lane.default_descent(slot_idx)
    }

    /// Returns `true` when slot `slot_idx` is a `DeclaredRole::RouteOnly` prefix whose active
    /// `DirectoryInput` manifest requests descendants at or below that directory.
    pub fn slot_has_requested_descendants(&self, slot_idx: usize) -> bool {
        self.lane.slot_has_requested_descendants(slot_idx)
    }

    pub fn enrich_donor_attributes(
        &mut self,
        slot_idx: usize,
    ) -> Result<Option<Arc<Metadata>>, EffectError> {
        let rel = self.slot_rel(slot_idx)?;
        self.lane
            .enrich_donor_attributes(slot_idx)
            .map_err(|e| EffectError::from_inspect("enrich_donor_attributes", rel, &e).on_donor())
    }

    pub fn enrich_donor_link(&mut self, slot_idx: usize) -> Result<PathBuf, EffectError> {
        let rel = self.slot_rel(slot_idx)?;
        self.lane
            .enrich_donor_link(slot_idx)
            .map_err(|e| EffectError::from_inspect("enrich_donor_link", rel, &e).on_donor())
    }

    pub fn enrich_target_attributes(
        &mut self,
        slot_idx: usize,
    ) -> Result<Option<Arc<Metadata>>, EffectError> {
        let rel = self.slot_rel(slot_idx)?;
        self.lane
            .enrich_target_attributes(slot_idx)
            .map_err(|e| EffectError::from_inspect("enrich_target_attributes", rel, &e))
    }

    pub fn enrich_target_link(&mut self, slot_idx: usize) -> Result<PathBuf, EffectError> {
        let rel = self.slot_rel(slot_idx)?;
        self.lane
            .enrich_target_link(slot_idx)
            .map_err(|e| EffectError::from_inspect("enrich_target_link", rel, &e))
    }

    pub fn enrich_donor_xattrs(
        &mut self,
        slot_idx: usize,
        ns: XattrNamespace,
    ) -> Result<Option<Arc<XattrObservation>>, EffectError> {
        let rel = self.slot_rel(slot_idx)?;
        self.lane
            .enrich_donor_xattrs(slot_idx, ns)
            .map_err(|e| EffectError::from_inspect("enrich_donor_xattrs", rel, &e).on_donor())
    }

    pub fn enrich_target_xattrs(
        &mut self,
        slot_idx: usize,
        ns: XattrNamespace,
    ) -> Result<Option<Arc<XattrObservation>>, EffectError> {
        let rel = self.slot_rel(slot_idx)?;
        self.lane
            .enrich_target_xattrs(slot_idx, ns)
            .map_err(|e| EffectError::from_inspect("enrich_target_xattrs", rel, &e))
    }

    /// Pure-metadata, zero-`FIEMAP` inode-privacy classification for a paired regular file slot.
    ///
    /// Checks `(st_dev, st_ino)` equality (`SameInode`) and `target_meta.nlink() > 1`
    /// (`DistinctMultiplyLinkedInode`) strictly from `Metadata`, independent of file length and
    /// without requiring the Linux `file-comparison` backend. Returns `Ok(None)` when the slot
    /// is not a paired regular file. Does not bind a renewal obligation (safe for read-only audit).
    pub fn classify_pair_inode_relation(
        &mut self,
        slot_idx: usize,
    ) -> Result<Option<InodeRelation>, EffectError> {
        let rel = self.slot_rel(slot_idx)?;
        self.lane
            .classify_pair_inode_relation(slot_idx)
            .map_err(|e| EffectError::from_pair_probe("classify_pair_inode_relation", rel, &e))
    }

    /// Lazily probe pairwise Btrfs extent sharing and inode-privacy relation for a paired
    /// regular file slot.
    ///
    /// Performs zero `FIEMAP` syscalls unless invoked. Returns `Ok(None)` when the slot is not a
    /// paired regular file or when donor and target lengths differ. In [`Self::preview`] mode this
    /// runs the same read-only probe so previews accurately project opt-in sharing renewals without
    /// mutating the filesystem.
    pub fn probe_pair_sharing(
        &mut self,
        slot_idx: usize,
    ) -> Result<Option<PairSharing>, EffectError> {
        let rel = self.slot_rel(slot_idx)?;
        self.lane
            .probe_pair_sharing(slot_idx)
            .map_err(|e| EffectError::from_pair_probe("probe_pair_sharing", rel, &e))
    }

    #[inline]
    fn slot_rel(&self, slot_idx: usize) -> Result<PathBuf, EffectError> {
        if slot_idx >= self.lane.len() {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.relative(),
                format!(
                    "slot index {slot_idx} out of bounds (len={})",
                    self.lane.len()
                ),
            ));
        }
        Ok(self.lane.entry(slot_idx).rel.to_path_buf())
    }

    #[inline]
    fn claim_slot(&mut self, slot_idx: usize) -> Result<EntrySummary, EffectError> {
        self.claim_slot_inner(slot_idx, false)
    }

    #[inline]
    fn claim_slot_inner(
        &mut self,
        slot_idx: usize,
        allow_omitted: bool,
    ) -> Result<EntrySummary, EffectError> {
        let len = self.lane.len();
        if slot_idx >= len {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.relative(),
                format!("slot index {slot_idx} out of bounds (len={len})"),
            ));
        }
        let summary = self.lane.entry_summary(slot_idx);
        if summary.omitted && !allow_omitted {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "cannot select an effect on an omitted slot",
            ));
        }
        if !self.seen.mark(slot_idx) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "slot already has a selected action",
            ));
        }
        self.selected_count += 1;
        Ok(summary)
    }

    fn check_donor_leaf_present(&self, slot_idx: usize) -> Result<(), EffectError> {
        let view = self.lane.entry(slot_idx);
        match view.source {
            SourceObservation::Observed(Some(_)) => Ok(()),
            _ => Err(EffectError::invalid_choice(
                "prepare_leaf",
                view.rel,
                "donor leaf missing during payload enrichment",
            )),
        }
    }

    fn enrich_donor_desired_xattrs(
        &mut self,
        slot_idx: usize,
    ) -> Result<Option<Box<DesiredXattrs>>, EffectError> {
        let Some(ns) = self.xattr_policy.namespace() else {
            return Ok(None);
        };
        let rel = self.slot_rel(slot_idx)?;
        let obs = self
            .lane
            .enrich_donor_xattrs(slot_idx, ns)
            .map_err(|e| EffectError::from_inspect("enrich_donor_xattrs", &rel, &e).on_donor())?;
        match obs.as_deref() {
            Some(XattrObservation::Supported(set)) => {
                if set.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(Box::new(DesiredXattrs {
                        policy: self.xattr_policy,
                        xattrs: Arc::new(set.clone()),
                    })))
                }
            }
            Some(XattrObservation::Unsupported) => {
                if self.xattr_policy.is_required() {
                    Err(EffectError::unsupported(
                        "enrich_donor_xattrs",
                        rel,
                        "extended attributes are unsupported on donor filesystem",
                    )
                    .on_donor())
                } else {
                    Ok(None)
                }
            }
            None => Ok(None),
        }
    }

    fn enrich_paired_dir_xattrs(
        &mut self,
        slot_idx: usize,
    ) -> Result<Option<Box<DesiredXattrs>>, EffectError> {
        let Some(ns) = self.xattr_policy.namespace() else {
            return Ok(None);
        };
        let rel = self.slot_rel(slot_idx)?;
        let donor_obs = self
            .lane
            .enrich_donor_xattrs(slot_idx, ns)
            .map_err(|e| EffectError::from_inspect("enrich_donor_xattrs", &rel, &e).on_donor())?;
        let target_obs = self
            .lane
            .enrich_target_xattrs(slot_idx, ns)
            .map_err(|e| EffectError::from_inspect("enrich_target_xattrs", &rel, &e))?;
        let (Some(d), Some(t)) = (donor_obs.as_deref(), target_obs.as_deref()) else {
            return Ok(None);
        };
        match xattrs_equal(d, t) {
            Some(true) => Ok(None),
            Some(false) => {
                let set = d
                    .as_set()
                    .expect("xattrs_equal Some(false) implies Supported");
                Ok(Some(Box::new(DesiredXattrs {
                    policy: self.xattr_policy,
                    xattrs: Arc::new(set.clone()),
                })))
            }
            None => {
                if self.xattr_policy.is_required() {
                    Err(EffectError::unsupported(
                        "xattrs",
                        rel,
                        "extended attributes are unsupported on donor or target filesystem",
                    ))
                } else {
                    Ok(None)
                }
            }
        }
    }

    fn enrich_donor_leaf_payload(
        &mut self,
        slot_idx: usize,
        kind: Kind,
    ) -> Result<LeafPayload, EffectError> {
        let (rel, source_abs) = {
            let view = self.lane.entry(slot_idx);
            let abs = match view.source {
                SourceObservation::Observed(Some(s)) => s.abs.to_path_buf(),
                _ => {
                    return Err(EffectError::invalid_choice(
                        "prepare_leaf",
                        view.rel,
                        "donor leaf missing during payload enrichment",
                    ));
                }
            };
            (view.rel.to_path_buf(), abs)
        };

        let xattrs = self.enrich_donor_desired_xattrs(slot_idx)?;

        match kind {
            Kind::File => {
                let meta = self
                    .lane
                    .enrich_donor_attributes(slot_idx)
                    .map_err(|e| {
                        EffectError::from_inspect("enrich_donor_attributes", &rel, &e).on_donor()
                    })?
                    .ok_or_else(|| {
                        EffectError::invalid_choice(
                            "enrich_donor_attributes",
                            &rel,
                            "donor file metadata absent",
                        )
                        .on_donor()
                    })?;
                Ok(LeafPayload::File {
                    source_abs,
                    metadata: meta,
                    xattrs,
                })
            }
            Kind::Symlink => {
                let link_target = self.lane.enrich_donor_link(slot_idx).map_err(|e| {
                    EffectError::from_inspect("enrich_donor_link", &rel, &e).on_donor()
                })?;
                let metadata = if cfg!(windows) {
                    self.lane.enrich_donor_attributes(slot_idx).map_err(|e| {
                        EffectError::from_inspect("enrich_donor_attributes", &rel, &e).on_donor()
                    })?
                } else {
                    None
                };
                Ok(LeafPayload::Symlink {
                    link_target,
                    metadata,
                    xattrs,
                })
            }
            _ => Err(EffectError::unsupported(
                "prepare_leaf",
                rel,
                "unsupported donor leaf kind",
            )),
        }
    }

    fn enrich_donor_dir_mode(&mut self, slot_idx: usize) -> Result<u32, EffectError> {
        let meta = self.enrich_donor_attributes(slot_idx)?;
        Ok(meta.as_deref().map_or(0o755, |m| mode_bits(m, 0o755)))
    }

    #[inline]
    fn reject_if_route_only(&self, slot_idx: usize, action: &str) -> Result<(), EffectError> {
        let len = self.lane.len();
        if slot_idx >= len {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.relative(),
                format!("slot index {slot_idx} out of bounds (len={len})"),
            ));
        }
        if self.lane.entry_summary(slot_idx).declared_role == Some(DeclaredRole::RouteOnly) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                format!("cannot select `{action}` on a DeclaredRole::RouteOnly slot"),
            ));
        }
        Ok(())
    }

    /// Leave this slot untouched. Zero heap allocations!
    #[inline]
    pub fn keep(&mut self, slot_idx: usize) -> Result<(), EffectError> {
        let summary = self.claim_slot(slot_idx)?;
        self.kept_leaves += 1;
        if summary.declared_role != Some(DeclaredRole::RouteOnly) {
            let is_preserved_boundary = match (summary.source_kind, summary.target_kind) {
                (SourceObservation::Observed(Available::Absent), Available::Present(_)) => true,
                (SourceObservation::Observed(Available::Present(_)), Available::Absent) => true,
                (SourceObservation::Observed(Available::Present(_)), Available::Present(_))
                    if summary.comparison == Comparison::Different =>
                {
                    true
                }
                (SourceObservation::NotRequested, Available::Present(_))
                    if self.lane.sides() == Sides::TARGET_ONLY =>
                {
                    true
                }
                _ => false,
            };
            if is_preserved_boundary {
                self.kept_retained += 1;
            }
        }
        Ok(())
    }

    /// Create an absent donor file or symlink directly (`O_CREAT | O_EXCL` or symlink).
    pub fn create_leaf(&mut self, slot_idx: usize) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "create_leaf")?;
        let summary = self.claim_slot(slot_idx)?;
        let src_kind = match summary.source_kind {
            SourceObservation::Observed(Available::Present(k @ (Kind::File | Kind::Symlink))) => k,
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "create_leaf requires an observed donor file or symlink",
                ));
            }
        };
        if summary.target_kind != Available::Absent {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "create_leaf requires target to be observed Absent",
            ));
        }
        if self.preview_mode {
            self.check_donor_leaf_present(slot_idx)?;
            self.preview_ops.push((slot_idx, PlannedAction::CreateLeaf));
            return Ok(());
        }
        let payload = self.enrich_donor_leaf_payload(slot_idx, src_kind)?;
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::CreateLeaf { payload },
        });
        Ok(())
    }

    /// Replace an existing target file or symlink with the observed donor file or symlink.
    ///
    /// Accepts paired leaves with `Comparison::Different` or `Comparison::NotAssessed`
    /// (for knowing callers whose `ObservationPolicy::shape()` deliberately chose
    /// `Assessment::Omit` to unconditionally overwrite without comparing), while always
    /// failing closed on `Comparison::Unsupported` and `Comparison::Unresolved`.
    pub fn replace_leaf(&mut self, slot_idx: usize, mode: ReplaceMode) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "replace_leaf")?;
        let summary = self.claim_slot_inner(slot_idx, true)?;
        let src_kind = match summary.source_kind {
            SourceObservation::Observed(Available::Present(k @ (Kind::File | Kind::Symlink))) => k,
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "replace_leaf requires an observed donor file or symlink",
                ));
            }
        };
        let old_kind = match summary.target_kind {
            Available::Present(k @ (Kind::File | Kind::Symlink)) => k,
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "replace_leaf requires an observed target file or symlink",
                ));
            }
        };
        classify_paired_leaf_comparison(summary.comparison, self.lane.entry(slot_idx).rel, true)?;
        if self.preview_mode {
            self.check_donor_leaf_present(slot_idx)?;
            self.preview_ops
                .push((slot_idx, PlannedAction::ReplaceLeaf(mode)));
            return Ok(());
        }
        let payload = self.enrich_donor_leaf_payload(slot_idx, src_kind)?;
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::ReplaceLeaf {
                mode,
                payload,
                old_kind,
            },
        });
        Ok(())
    }

    /// Explicitly renew a `Comparison::Equal` owned leaf without falsifying `Comparison::Equal`.
    pub fn renew_owned(
        &mut self,
        slot_idx: usize,
        mode: ReplaceMode,
        reason: &'static str,
    ) -> Result<(), EffectError> {
        self.renew_owned_with_sharing_plan(slot_idx, mode, reason, None)
    }

    fn renew_owned_with_sharing_plan(
        &mut self,
        slot_idx: usize,
        mode: ReplaceMode,
        reason: &'static str,
        sharing_plan: Option<SharingRenewalPlan>,
    ) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "renew_owned")?;
        let summary = self.claim_slot(slot_idx)?;
        let src_kind = match summary.source_kind {
            SourceObservation::Observed(Available::Present(k @ (Kind::File | Kind::Symlink))) => k,
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "renew_owned requires an observed donor file or symlink",
                ));
            }
        };
        let old_kind = match summary.target_kind {
            Available::Present(k @ (Kind::File | Kind::Symlink)) => k,
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "renew_owned requires an observed target file or symlink",
                ));
            }
        };
        if summary.comparison != Comparison::Equal {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "renew_owned requires Comparison::Equal",
            ));
        }
        if let Some(plan) = sharing_plan
            && plan.requires_reflink
            && let Some(cp) = self.copy_policy
            && cp != CopyPolicy::ReflinkRequired
        {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "active SharingPolicy requires CopyPolicy::ReflinkRequired",
            ));
        }
        if self.preview_mode {
            self.check_donor_leaf_present(slot_idx)?;
            self.preview_ops
                .push((slot_idx, PlannedAction::RenewOwned { mode, reason }));
            return Ok(());
        }
        let payload = self.enrich_donor_leaf_payload(slot_idx, src_kind)?;
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::RenewOwned {
                mode,
                payload,
                old_kind,
                reason,
                sharing_plan,
            },
        });
        Ok(())
    }

    /// Conform in-place executable metadata on a retained target regular file.
    pub fn conform_metadata(
        &mut self,
        slot_idx: usize,
        executable: bool,
    ) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "conform_metadata")?;
        let summary = self.claim_slot(slot_idx)?;
        if summary.target_kind != Available::Present(Kind::File) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "conform_metadata requires an observed target regular file",
            ));
        }
        if self.preview_mode {
            self.preview_ops
                .push((slot_idx, PlannedAction::ConformMetadata { executable }));
            return Ok(());
        }
        let target_metadata = self.enrich_target_attributes(slot_idx)?.ok_or_else(|| {
            EffectError::invalid_choice(
                "conform_metadata",
                self.lane.entry(slot_idx).rel,
                "target file metadata absent",
            )
        })?;
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::ConformMetadata {
                executable,
                target_metadata,
            },
        });
        Ok(())
    }

    /// Conform in-place extended attributes in `ns` on a retained matching target entry
    /// without re-cloning or replacing file contents.
    pub fn conform_xattrs(
        &mut self,
        slot_idx: usize,
        ns: XattrNamespace,
    ) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "conform_xattrs")?;
        let summary = self.claim_slot(slot_idx)?;
        let matching_kinds = matches!(
            (summary.source_kind, summary.target_kind),
            (
                SourceObservation::Observed(Available::Present(Kind::File)),
                Available::Present(Kind::File)
            ) | (
                SourceObservation::Observed(Available::Present(Kind::Symlink)),
                Available::Present(Kind::Symlink)
            ) | (
                SourceObservation::Observed(Available::Present(Kind::Directory)),
                Available::Present(Kind::Directory)
            )
        );
        if !matching_kinds {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "conform_xattrs requires matching observed donor and target entries",
            ));
        }
        if self.preview_mode {
            self.preview_ops
                .push((slot_idx, PlannedAction::ConformXattrs(ns)));
            return Ok(());
        }
        let rel = self.slot_rel(slot_idx)?;
        let policy = if self.xattr_policy.is_required() {
            XattrSyncPolicy::Require(ns)
        } else {
            XattrSyncPolicy::BestEffort(ns)
        };
        let donor_obs = self.enrich_donor_xattrs(slot_idx, ns)?;
        match donor_obs.as_deref() {
            Some(XattrObservation::Supported(set)) => {
                self.ops.push(BoundSlotOp {
                    slot_idx,
                    action: BoundAction::ConformXattrs {
                        namespace: ns,
                        policy,
                        desired: Arc::new(set.clone()),
                    },
                });
                Ok(())
            }
            Some(XattrObservation::Unsupported) => {
                if policy.is_required() {
                    Err(EffectError::unsupported(
                        "enrich_donor_xattrs",
                        rel,
                        "extended attributes are unsupported on donor filesystem",
                    ))
                } else {
                    Ok(())
                }
            }
            None => Err(EffectError::invalid_choice(
                "conform_xattrs",
                rel,
                "donor entry absent during xattr conformance",
            )),
        }
    }

    /// Remove a target-only file or symlink. Refuses `SourceObservation::NotRequested` or present donor.
    pub fn remove_leaf(&mut self, slot_idx: usize) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "remove_leaf")?;
        let summary = self.claim_slot(slot_idx)?;
        if !matches!(
            summary.source_kind,
            SourceObservation::Observed(Available::Absent)
        ) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "remove_leaf requires source to be observed Absent (never NotRequested or Present)",
            ));
        }
        let old_kind = match summary.target_kind {
            Available::Present(k @ (Kind::File | Kind::Symlink)) => k,
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "remove_leaf requires an observed target file or symlink",
                ));
            }
        };
        if self.preview_mode {
            self.preview_ops.push((slot_idx, PlannedAction::RemoveLeaf));
            return Ok(());
        }
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::RemoveLeaf { old_kind },
        });
        Ok(())
    }

    /// Traverse an existing target directory strictly as a routing ancestor WITHOUT
    /// managing its permissions or extended attributes.
    ///
    /// Performs zero attribute or xattr acquisition and zero metadata writes in both
    /// preview and execution. Legal on [`DeclaredRole::RouteOnly`] slots (requiring paired
    /// real directories) as well as ordinary search/container directories.
    pub fn traverse_dir(&mut self, slot_idx: usize, child_context: C) -> Result<(), EffectError> {
        if slot_idx < self.lane.len()
            && self.lane.entry_summary(slot_idx).declared_role == Some(DeclaredRole::RouteOnly)
        {
            let summary = self.lane.entry_summary(slot_idx);
            let paired_dirs = matches!(
                summary.source_kind,
                SourceObservation::Observed(Available::Present(Kind::Directory))
            ) && summary.target_kind == Available::Present(Kind::Directory);
            if !paired_dirs {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "traverse_dir on a DeclaredRole::RouteOnly slot requires paired real directories",
                ));
            }
        }
        let summary = self.claim_slot(slot_idx)?;
        if summary.target_kind != Available::Present(Kind::Directory) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "traverse_dir requires an observed target directory",
            ));
        }
        let sides = match summary.source_kind {
            SourceObservation::Observed(Available::Present(Kind::Directory)) => Sides::BOTH,
            SourceObservation::Observed(Available::Absent) | SourceObservation::NotRequested => {
                Sides::TARGET_ONLY
            }
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "traverse_dir is invalid when donor is a non-directory",
                ));
            }
        };
        if self.preview_mode {
            self.preview_ops
                .push((slot_idx, PlannedAction::TraverseDir));
            self.preview_descents.push(PlannedDescent {
                slot_idx,
                sides,
                context: child_context,
            });
            return Ok(());
        }
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::TraverseDir {
                sides,
                child_context,
            },
        });
        Ok(())
    }

    /// Descend into a selected existing target directory and manage its metadata
    /// (explicit `desired_mode` and/or extended attributes per active [`XattrSyncPolicy`]
    /// when paired).
    ///
    /// Refuses [`DeclaredRole::RouteOnly`] slots; use [`Self::traverse_dir`] to navigate
    /// unselected routing ancestors without acquiring or modifying metadata.
    pub fn keep_dir(
        &mut self,
        slot_idx: usize,
        child_context: C,
        desired_mode: Option<u32>,
    ) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "keep_dir")?;
        let summary = self.claim_slot(slot_idx)?;
        if summary.target_kind != Available::Present(Kind::Directory) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "keep_dir requires an observed target directory",
            ));
        }
        let sides = match summary.source_kind {
            SourceObservation::Observed(Available::Present(Kind::Directory)) => Sides::BOTH,
            SourceObservation::Observed(Available::Absent) | SourceObservation::NotRequested => {
                Sides::TARGET_ONLY
            }
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "keep_dir is invalid when donor is a non-directory",
                ));
            }
        };
        let desired_xattrs = if sides == Sides::BOTH {
            self.enrich_paired_dir_xattrs(slot_idx)?
        } else {
            None
        };
        if self.preview_mode {
            let conform_xattrs = desired_xattrs.as_deref().and_then(|d| d.policy.namespace());
            self.preview_ops.push((
                slot_idx,
                PlannedAction::KeepDir {
                    desired_mode,
                    conform_xattrs,
                },
            ));
            self.preview_descents.push(PlannedDescent {
                slot_idx,
                sides,
                context: child_context,
            });
            return Ok(());
        }
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::KeepDir {
                sides,
                child_context,
                desired_mode,
                desired_xattrs,
            },
        });
        Ok(())
    }

    /// Create an absent donor directory subtree (`Default`, `VisibleDirect`, `PrivateStaged`, or `RequirePrivate`).
    pub fn create_dir(
        &mut self,
        slot_idx: usize,
        mode: CreateMode,
        child_context: C,
    ) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "create_dir")?;
        let summary = self.claim_slot(slot_idx)?;
        if !matches!(
            summary.source_kind,
            SourceObservation::Observed(Available::Present(Kind::Directory))
        ) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "create_dir requires an observed donor directory",
            ));
        }
        if summary.target_kind != Available::Absent {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "create_dir requires target to be observed Absent",
            ));
        }
        if self.preview_mode {
            self.preview_ops
                .push((slot_idx, PlannedAction::CreateDir(mode)));
            self.preview_descents.push(PlannedDescent {
                slot_idx,
                sides: Sides::SOURCE_ONLY,
                context: child_context,
            });
            return Ok(());
        }
        let desired_mode = self.enrich_donor_dir_mode(slot_idx)?;
        let desired_xattrs = self.enrich_donor_desired_xattrs(slot_idx)?;
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::CreateDir {
                mode,
                desired_mode,
                desired_xattrs,
                sides: Sides::SOURCE_ONLY,
                child_context,
            },
        });
        Ok(())
    }

    /// Queue a lazy routing-only ancestor directory materialized only on first descendant
    /// write, WITHOUT acquiring or copying donor permissions or extended attributes.
    ///
    /// Performs zero attribute or xattr acquisition in both preview and execution. When
    /// materialized, creates a standard umask-respecting directory (`fs::create_dir`) with
    /// zero chmods and zero xattr writes. Legal on [`DeclaredRole::RouteOnly`] slots as well
    /// as ordinary search/container routes.
    pub fn create_route_if_needed(
        &mut self,
        slot_idx: usize,
        child_context: C,
    ) -> Result<(), EffectError> {
        let summary = self.claim_slot(slot_idx)?;
        if !matches!(
            summary.source_kind,
            SourceObservation::Observed(Available::Present(Kind::Directory))
        ) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "create_route_if_needed requires an observed donor directory",
            ));
        }
        if summary.target_kind != Available::Absent {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "create_route_if_needed requires target to be observed Absent",
            ));
        }
        if self.preview_mode {
            self.preview_ops
                .push((slot_idx, PlannedAction::CreateRouteIfNeeded));
            self.preview_descents.push(PlannedDescent {
                slot_idx,
                sides: Sides::SOURCE_ONLY,
                context: child_context,
            });
            return Ok(());
        }
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::CreateRouteIfNeeded {
                sides: Sides::SOURCE_ONLY,
                child_context,
            },
        });
        Ok(())
    }

    /// Queue a lazy managed `CreateIfNeeded` ancestor directory (materialized only on first
    /// descendant write), inheriting donor permissions and active extended attributes.
    ///
    /// Refuses [`DeclaredRole::RouteOnly`] slots; use [`Self::create_route_if_needed`] for
    /// unselected routing ancestors that must not acquire or copy donor metadata.
    pub fn create_if_needed(
        &mut self,
        slot_idx: usize,
        child_context: C,
    ) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "create_if_needed")?;
        let summary = self.claim_slot(slot_idx)?;
        if !matches!(
            summary.source_kind,
            SourceObservation::Observed(Available::Present(Kind::Directory))
        ) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "create_if_needed requires an observed donor directory",
            ));
        }
        if summary.target_kind != Available::Absent {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "create_if_needed requires target to be observed Absent",
            ));
        }
        let desired_xattrs = self.enrich_donor_desired_xattrs(slot_idx)?;
        if self.preview_mode {
            let copy_xattrs = desired_xattrs.as_deref().and_then(|d| d.policy.namespace());
            self.preview_ops
                .push((slot_idx, PlannedAction::CreateIfNeeded { copy_xattrs }));
            self.preview_descents.push(PlannedDescent {
                slot_idx,
                sides: Sides::SOURCE_ONLY,
                context: child_context,
            });
            return Ok(());
        }
        let desired_mode = self.enrich_donor_dir_mode(slot_idx)?;
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::CreateIfNeeded {
                desired_mode,
                desired_xattrs,
                sides: Sides::SOURCE_ONLY,
                child_context,
            },
        });
        Ok(())
    }

    /// Remove a target-only directory subtree bottom-up. Refuses `NotRequested` or present donor.
    pub fn remove_dir(&mut self, slot_idx: usize, child_context: C) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "remove_dir")?;
        let summary = self.claim_slot(slot_idx)?;
        if !matches!(
            summary.source_kind,
            SourceObservation::Observed(Available::Absent)
        ) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "remove_dir requires source to be observed Absent (never NotRequested or Present)",
            ));
        }
        if summary.target_kind != Available::Present(Kind::Directory) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "remove_dir requires an observed target directory",
            ));
        }
        if self.preview_mode {
            self.preview_ops.push((slot_idx, PlannedAction::RemoveDir));
            self.preview_descents.push(PlannedDescent {
                slot_idx,
                sides: Sides::TARGET_ONLY,
                context: child_context,
            });
            return Ok(());
        }
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::RemoveDir {
                sides: Sides::TARGET_ONLY,
                child_context,
            },
        });
        Ok(())
    }

    /// Non-destructive leaf -> directory replacement via private `ExpandStage`.
    pub fn expand(&mut self, slot_idx: usize, child_context: C) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "expand")?;
        let summary = self.claim_slot(slot_idx)?;
        if !matches!(
            summary.source_kind,
            SourceObservation::Observed(Available::Present(Kind::Directory))
        ) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "expand requires an observed donor directory",
            ));
        }
        let old_kind = match summary.target_kind {
            Available::Present(k @ (Kind::File | Kind::Symlink)) => k,
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "expand requires an observed target file or symlink",
                ));
            }
        };
        if self.preview_mode {
            self.preview_ops.push((slot_idx, PlannedAction::Expand));
            self.preview_descents.push(PlannedDescent {
                slot_idx,
                sides: Sides::SOURCE_ONLY,
                context: child_context,
            });
            return Ok(());
        }
        let desired_mode = self.enrich_donor_dir_mode(slot_idx)?;
        let desired_xattrs = self.enrich_donor_desired_xattrs(slot_idx)?;
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::Expand {
                desired_mode,
                desired_xattrs,
                sides: Sides::SOURCE_ONLY,
                child_context,
                old_kind,
            },
        });
        Ok(())
    }

    /// Directory -> leaf replacement guarded by a bounded read-only preflight on `Walker`.
    pub fn collapse(&mut self, slot_idx: usize, child_context: C) -> Result<(), EffectError> {
        self.reject_if_route_only(slot_idx, "collapse")?;
        if !self
            .lane
            .slot_allows_unrestricted_subtree_collapse(slot_idx)
        {
            return Err(EffectError::refused(
                "collapse",
                self.lane.entry(slot_idx).rel,
                "refusing directory-to-leaf collapse under narrowed manifest focus",
            ));
        }
        let summary = self.claim_slot(slot_idx)?;
        let src_kind = match summary.source_kind {
            SourceObservation::Observed(Available::Present(k @ (Kind::File | Kind::Symlink))) => k,
            _ => {
                return Err(EffectError::invalid_choice(
                    "select",
                    self.lane.entry(slot_idx).rel,
                    "collapse requires an observed donor file or symlink",
                ));
            }
        };
        if summary.target_kind != Available::Present(Kind::Directory) {
            return Err(EffectError::invalid_choice(
                "select",
                self.lane.entry(slot_idx).rel,
                "collapse requires an observed target directory",
            ));
        }
        if self.preview_mode {
            self.check_donor_leaf_present(slot_idx)?;
            let _ = child_context;
            self.preview_ops.push((slot_idx, PlannedAction::Collapse));
            return Ok(());
        }
        let payload = self.enrich_donor_leaf_payload(slot_idx, src_kind)?;
        self.ops.push(BoundSlotOp {
            slot_idx,
            action: BoundAction::Collapse {
                payload,
                child_context,
            },
        });
        Ok(())
    }

    fn validate_exhaustive(&self) -> Result<(), EffectError> {
        let len = self.lane.len();
        if self.selected_count < len {
            for idx in 0..len {
                if !self.seen.is_set(idx) && !self.lane.entry_summary(idx).omitted {
                    return Err(EffectError::invalid_choice(
                        "seal",
                        self.lane.entry(idx).rel,
                        "observed slot did not receive a selection before sealing",
                    ));
                }
            }
        }
        if let Some(cp) = self.copy_policy
            && cp != CopyPolicy::ReflinkRequired
        {
            for op in &self.ops {
                if let BoundAction::RenewOwned {
                    sharing_plan: Some(plan),
                    ..
                } = &op.action
                    && plan.requires_reflink
                {
                    return Err(EffectError::invalid_choice(
                        "seal",
                        self.lane.entry(op.slot_idx).rel,
                        "bound extent-sharing renewal requires CopyPolicy::ReflinkRequired",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Seal and validate the immediate lane batch BEFORE the first filesystem write.
    pub(crate) fn seal(self) -> Result<SealedLaneSelection<C>, EffectError> {
        self.validate_exhaustive()?;
        Ok(SealedLaneSelection {
            ops: self.ops,
            kept_leaves: self.kept_leaves,
            kept_retained: self.kept_retained,
            sharing_accounting: self.sharing_accounting,
        })
    }
}

/// Pure effect-lowering policy living strictly in `transfer/sync`.
///
/// Selects legal actions on observed slots through a borrowed [`SelectionBuilder`]
/// without mutating the filesystem or poisoning peer lanes. All choices are checked and
/// sealed BEFORE the first filesystem write of the batch executes.
pub trait EffectPolicy<C> {
    fn select(&self, builder: &mut SelectionBuilder<'_, C>) -> Result<(), EffectError>;

    /// Optional read-only preflight check invoked for every target descendant during
    /// `Collapse` BEFORE any child is deleted. Receives the original receiver `lane` ID,
    /// the inherited context `ctx`, the full `logical_rel` path from the target root, and
    /// the target-only `entry`. Return `Err(...)` to refuse the collapse non-destructively
    /// (zero deletions).
    fn check_collapse_descendant(
        &self,
        _lane: usize,
        _ctx: &C,
        _logical_rel: &Path,
        _entry: EntryView<'_>,
    ) -> Result<(), EffectError> {
        Ok(())
    }

    /// Optional stable behavioral descriptor of this effect policy for checkpoint drift
    /// detection across pause/resume (`None` by default; built-in [`MirrorEffectPolicy`]
    /// covers all of its configuration fields automatically).
    fn policy_descriptor(&self) -> Option<String> {
        None
    }
}

impl<C, E: EffectPolicy<C> + ?Sized> EffectPolicy<C> for &E {
    fn select(&self, builder: &mut SelectionBuilder<'_, C>) -> Result<(), EffectError> {
        (**self).select(builder)
    }

    fn check_collapse_descendant(
        &self,
        lane: usize,
        ctx: &C,
        logical_rel: &Path,
        entry: EntryView<'_>,
    ) -> Result<(), EffectError> {
        (**self).check_collapse_descendant(lane, ctx, logical_rel, entry)
    }

    fn policy_descriptor(&self) -> Option<String> {
        (**self).policy_descriptor()
    }
}

/// Default streaming mirror effect policy.
///
/// Defaults to the low-overhead happy path:
/// - `create_mode = CreateMode::Default` (inherits `ScopeOptions::publication`, which defaults to `PublicationPolicy::VisibleDirect`)
/// - `replace_mode = ReplaceMode::DirectReplace`
/// - `remove_target_only = true`
/// - `renew_equal_files = false`
/// - `allow_replace_not_assessed = false`
#[derive(Clone, Copy, Debug)]
pub struct MirrorEffectPolicy {
    pub create_mode: CreateMode,
    pub replace_mode: ReplaceMode,
    pub remove_target_only: bool,
    pub renew_equal_files: bool,
    /// Opt-in override allowing paired leaves with `Comparison::NotAssessed` (e.g. from
    /// `ObservationPolicy::shape()` returning `Assessment::Omit`) to lower to `ReplaceLeaf`
    /// unconditionally. `Comparison::Unsupported` and `Comparison::Unresolved` always remain
    /// strictly fail-closed. Defaults to `false`.
    pub allow_replace_not_assessed: bool,
    /// Opt-in extended attribute synchronization policy. Defaults to [`XattrSyncPolicy::Disabled`]
    /// (zero xattr syscalls and zero allocations).
    pub xattr_policy: XattrSyncPolicy,
    /// Opt-in pairwise Btrfs extent-sharing verification and repair policy for `Comparison::Equal`
    /// regular files. Defaults to [`SharingPolicy::Disabled`] (zero `FIEMAP` syscalls and zero
    /// allocations).
    pub sharing_policy: SharingPolicy,
}

impl Default for MirrorEffectPolicy {
    fn default() -> Self {
        Self {
            create_mode: CreateMode::Default,
            replace_mode: ReplaceMode::DirectReplace,
            remove_target_only: true,
            renew_equal_files: false,
            allow_replace_not_assessed: false,
            xattr_policy: XattrSyncPolicy::Disabled,
            sharing_policy: SharingPolicy::Disabled,
        }
    }
}

impl MirrorEffectPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_create_mode(mut self, mode: CreateMode) -> Self {
        self.create_mode = mode;
        self
    }

    pub fn with_publication_policy(mut self, policy: PublicationPolicy) -> Self {
        self.create_mode = CreateMode::from(policy);
        self
    }

    pub fn with_replace_mode(mut self, mode: ReplaceMode) -> Self {
        self.replace_mode = mode;
        self
    }

    pub fn with_remove_target_only(mut self, remove: bool) -> Self {
        self.remove_target_only = remove;
        self
    }

    pub fn with_renew_equal_files(mut self, renew: bool) -> Self {
        self.renew_equal_files = renew;
        self
    }

    pub fn with_replace_not_assessed(mut self, allow: bool) -> Self {
        self.allow_replace_not_assessed = allow;
        self
    }

    pub fn with_xattr_policy(mut self, policy: XattrSyncPolicy) -> Self {
        self.xattr_policy = policy;
        self
    }

    pub fn with_sharing_policy(mut self, policy: SharingPolicy) -> Self {
        self.sharing_policy = policy;
        self
    }
}

/// Extract Unix permission bits (defaulting cleanly on non-Unix).
pub(crate) fn mode_bits(meta: &Metadata, default_mode: u32) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = default_mode;
        meta.permissions().mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        default_mode
    }
}

impl<C: Clone> EffectPolicy<C> for MirrorEffectPolicy {
    fn select(&self, builder: &mut SelectionBuilder<'_, C>) -> Result<(), EffectError> {
        builder.validate_sharing_policy(self.sharing_policy, self.renew_equal_files)?;
        let effective_xattr = if self.xattr_policy.is_enabled() {
            self.xattr_policy
        } else {
            builder.xattr_policy()
        };
        if effective_xattr.is_enabled() {
            builder.set_xattr_policy(effective_xattr);
        }
        let count = builder.len();
        for idx in 0..count {
            let summary = builder.entry_summary(idx);
            if summary.declared_role == Some(DeclaredRole::RouteOnly) {
                if summary.omitted {
                    if matches!(
                        summary.target_kind,
                        Available::Present(Kind::File | Kind::Symlink | Kind::Other)
                    ) {
                        return Err(EffectError::refused(
                            "prepare",
                            builder.entry(idx).rel,
                            "routing-only prefix blocked by non-directory target entry",
                        ));
                    }
                    continue;
                }
                match (summary.source_kind, summary.target_kind) {
                    (
                        SourceObservation::Observed(Available::Present(Kind::Directory)),
                        Available::Present(Kind::Directory),
                    ) => {
                        let child_context = builder
                            .default_descent(idx)
                            .map(|d| d.context.clone())
                            .unwrap_or_else(|| builder.context().clone());
                        builder.traverse_dir(idx, child_context)?;
                    }
                    (
                        SourceObservation::Observed(Available::Present(Kind::Directory)),
                        Available::Absent,
                    ) => {
                        let child_context = builder
                            .default_descent(idx)
                            .map(|d| d.context.clone())
                            .unwrap_or_else(|| builder.context().clone());
                        builder.create_route_if_needed(idx, child_context)?;
                    }
                    (
                        SourceObservation::Observed(Available::Absent)
                        | SourceObservation::NotRequested,
                        Available::Present(Kind::Directory),
                    ) if builder.slot_has_requested_descendants(idx) => {
                        // Missing or unrequested donor prefix while the target directory exists
                        // and descendants were explicitly requested: refuse instead of leaving
                        // requested children unanswered and falsely earning satisfaction.
                        return Err(EffectError::refused(
                            "prepare",
                            builder.entry(idx).rel,
                            "routing-only prefix has missing or unrequested donor directory while descendants were requested",
                        ));
                    }
                    (
                        SourceObservation::Observed(Available::Present(Kind::Directory)),
                        Available::NotRequested,
                    ) if builder.slot_has_requested_descendants(idx) => {
                        return Err(EffectError::refused(
                            "prepare",
                            builder.entry(idx).rel,
                            "routing-only prefix has unrequested target directory while descendants were requested",
                        ));
                    }
                    (
                        SourceObservation::Observed(Available::Absent)
                        | SourceObservation::NotRequested,
                        Available::Absent
                        | Available::NotRequested
                        | Available::Present(Kind::Directory),
                    )
                    | (
                        SourceObservation::Observed(Available::Present(Kind::Directory)),
                        Available::NotRequested,
                    ) => {
                        // Missing on both, target not requested, or target-only route with zero
                        // requested descendants: NEVER delete unlisted siblings or remove the prefix!
                        builder.keep(idx)?;
                    }
                    (_, Available::Present(Kind::File | Kind::Symlink | Kind::Other)) => {
                        return Err(EffectError::refused(
                            "prepare",
                            builder.entry(idx).rel,
                            "routing-only prefix blocked by non-directory target entry",
                        ));
                    }
                    (
                        SourceObservation::Observed(Available::Present(
                            Kind::File | Kind::Symlink | Kind::Other,
                        )),
                        _,
                    ) => {
                        return Err(EffectError::refused(
                            "prepare",
                            builder.entry(idx).rel,
                            "routing-only prefix requires a donor directory, not a leaf",
                        ));
                    }
                    _ => {
                        return Err(EffectError::unsupported(
                            "prepare",
                            builder.entry(idx).rel,
                            "routing-only prefix kind unavailable",
                        ));
                    }
                }
                continue;
            }
            if summary.omitted {
                // Paired leaves whose `ObservationPolicy::shape()` returned `Assessment::Omit`
                // carry `Comparison::NotAssessed` with `omitted == true`. Route them through
                // paired-leaf classification so default `MirrorEffectPolicy` fails closed while
                // `allow_replace_not_assessed == true` unconditionally replaces them.
                let is_paired_leaf = matches!(
                    summary.source_kind,
                    SourceObservation::Observed(Available::Present(Kind::File | Kind::Symlink))
                ) && matches!(
                    summary.target_kind,
                    Available::Present(Kind::File | Kind::Symlink)
                );
                if !is_paired_leaf {
                    continue;
                }
            }
            if matches!(
                summary.source_kind,
                SourceObservation::Observed(Available::Present(Kind::Other))
            ) {
                return Err(EffectError::unsupported(
                    "prepare",
                    builder.entry(idx).rel,
                    "unsupported donor physical kind",
                ));
            }
            if summary.target_kind == Available::Present(Kind::Other) {
                return Err(EffectError::unsupported(
                    "prepare",
                    builder.entry(idx).rel,
                    "unsupported target physical kind",
                ));
            }
            match summary.source_kind {
                SourceObservation::NotRequested => {
                    // CRITICAL INVARIANT: `NotRequested` NEVER grants creation or deletion authority.
                    builder.keep(idx)?;
                }
                SourceObservation::Observed(Available::Absent) => {
                    if !self.remove_target_only {
                        builder.keep(idx)?;
                    } else {
                        match summary.target_kind {
                            Available::Present(Kind::File | Kind::Symlink) => {
                                builder.remove_leaf(idx)?
                            }
                            Available::Present(Kind::Directory) => {
                                let child_context = builder
                                    .default_descent(idx)
                                    .map(|d| d.context.clone())
                                    .unwrap_or_else(|| builder.context().clone());
                                builder.remove_dir(idx, child_context)?;
                            }
                            Available::Absent | Available::NotRequested => builder.keep(idx)?,
                            _ => {
                                return Err(EffectError::unsupported(
                                    "prepare",
                                    builder.entry(idx).rel,
                                    "unsupported target kind during mirror lowering",
                                ));
                            }
                        }
                    }
                }
                SourceObservation::Observed(Available::Present(
                    src_kind @ (Kind::File | Kind::Symlink),
                )) => match summary.target_kind {
                    Available::Absent => builder.create_leaf(idx)?,
                    Available::NotRequested => builder.keep(idx)?,
                    Available::Present(Kind::File | Kind::Symlink) => {
                        match classify_paired_leaf_comparison(
                            summary.comparison,
                            builder.entry(idx).rel,
                            self.allow_replace_not_assessed,
                        )? {
                            PairedLeafVerdict::Equal => {
                                if self.renew_equal_files && src_kind == Kind::File {
                                    builder.renew_owned(idx, self.replace_mode, "renew_equal")?;
                                } else {
                                    let sharing_decision = builder.select_equal_file_sharing(
                                        idx,
                                        self.sharing_policy,
                                        self.replace_mode,
                                    )?;
                                    if sharing_decision.renew_reason().is_some() {
                                        // Already claimed and bound with SharingRenewalPlan.
                                    } else if let Some(ns) = effective_xattr.namespace() {
                                        let donor_obs = builder.enrich_donor_xattrs(idx, ns)?;
                                        let target_obs = builder.enrich_target_xattrs(idx, ns)?;
                                        let eq = match (donor_obs.as_deref(), target_obs.as_deref())
                                        {
                                            (Some(d), Some(t)) => xattrs_equal(d, t),
                                            _ => Some(true),
                                        };
                                        match eq {
                                            Some(true) => builder.keep(idx)?,
                                            Some(false) => builder.conform_xattrs(idx, ns)?,
                                            None => {
                                                if effective_xattr.is_required() {
                                                    return Err(EffectError::unsupported(
                                                        "xattrs",
                                                        builder.entry(idx).rel,
                                                        "extended attributes are unsupported on donor or target filesystem",
                                                    ));
                                                }
                                                builder.keep(idx)?;
                                            }
                                        }
                                    } else {
                                        // ZERO allocations for settled `Keep` leaves!
                                        builder.keep(idx)?;
                                    }
                                }
                            }
                            PairedLeafVerdict::Different | PairedLeafVerdict::NotAssessed => {
                                builder.replace_leaf(idx, self.replace_mode)?;
                            }
                        }
                    }
                    Available::Present(Kind::Directory) => {
                        let child_context = builder
                            .default_descent(idx)
                            .map(|d| d.context.clone())
                            .unwrap_or_else(|| builder.context().clone());
                        builder.collapse(idx, child_context)?;
                    }
                    _ => {
                        return Err(EffectError::unsupported(
                            "prepare",
                            builder.entry(idx).rel,
                            "unsupported target kind during mirror lowering",
                        ));
                    }
                },
                SourceObservation::Observed(Available::Present(Kind::Directory)) => {
                    match summary.target_kind {
                        Available::Absent => {
                            let child_context = builder
                                .default_descent(idx)
                                .map(|d| d.context.clone())
                                .unwrap_or_else(|| builder.context().clone());
                            builder.create_dir(idx, self.create_mode, child_context)?;
                        }
                        Available::NotRequested => builder.keep(idx)?,
                        Available::Present(Kind::Directory) => {
                            let child_context = builder
                                .default_descent(idx)
                                .map(|d| d.context.clone())
                                .unwrap_or_else(|| builder.context().clone());
                            builder.keep_dir(idx, child_context, None)?;
                        }
                        Available::Present(Kind::File | Kind::Symlink) => {
                            let child_context = builder
                                .default_descent(idx)
                                .map(|d| d.context.clone())
                                .unwrap_or_else(|| builder.context().clone());
                            builder.expand(idx, child_context)?;
                        }
                        _ => {
                            return Err(EffectError::unsupported(
                                "prepare",
                                builder.entry(idx).rel,
                                "unsupported target kind for donor directory",
                            ));
                        }
                    }
                }
                SourceObservation::Observed(Available::Present(Kind::Other)) => {
                    return Err(EffectError::unsupported(
                        "prepare",
                        builder.entry(idx).rel,
                        "unsupported donor physical kind",
                    ));
                }
                SourceObservation::Observed(Available::NotRequested | Available::Failed(_)) => {
                    return Err(EffectError::unsupported(
                        "prepare",
                        builder.entry(idx).rel,
                        "donor kind unavailable",
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_collapse_descendant(
        &self,
        _lane: usize,
        _ctx: &C,
        logical_rel: &Path,
        entry: EntryView<'_>,
    ) -> Result<(), EffectError> {
        if !self.remove_target_only {
            return Err(EffectError::refused(
                "collapse_preflight",
                logical_rel,
                "collapse refused: target-only descendant removal is disabled",
            ));
        }
        match entry.target_kind() {
            Available::Present(Kind::File | Kind::Symlink | Kind::Directory) => Ok(()),
            _ => Err(EffectError::unsupported(
                "collapse_preflight",
                logical_rel,
                "collapse refused: unsupported target descendant kind",
            )),
        }
    }

    fn policy_descriptor(&self) -> Option<String> {
        Some(format!(
            "diff-dirs.mirror-effect.v1:create={:?}:replace={:?}:remove_target_only={}:renew_equal={}:replace_not_assessed={}:xattr={:?}:sharing={:?}",
            self.create_mode,
            self.replace_mode,
            self.remove_target_only,
            self.renew_equal_files,
            self.allow_replace_not_assessed,
            self.xattr_policy,
            self.sharing_policy,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PairedLeafVerdict {
    Equal,
    Different,
    NotAssessed,
}

fn classify_paired_leaf_comparison(
    comparison: Comparison,
    rel: &Path,
    allow_not_assessed: bool,
) -> Result<PairedLeafVerdict, EffectError> {
    match comparison {
        Comparison::Equal => Ok(PairedLeafVerdict::Equal),
        Comparison::Different => Ok(PairedLeafVerdict::Different),
        Comparison::NotAssessed if allow_not_assessed => Ok(PairedLeafVerdict::NotAssessed),
        Comparison::Unsupported { code } => Err(EffectError::unsupported(
            "prepare",
            rel,
            format!("unsupported comparison verdict ({code}); refusing to overwrite target"),
        )),
        Comparison::Unresolved { code } => Err(EffectError::unsupported(
            "prepare",
            rel,
            format!("unresolved comparison verdict ({code}); refusing to overwrite target"),
        )),
        Comparison::NotAssessed => Err(EffectError::unsupported(
            "prepare",
            rel,
            "leaf comparison was not assessed; refusing to overwrite target",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn mirror_paired_leaf_comparison_fails_closed_on_non_equal_non_different_verdicts() {
        let rel = Path::new("dir/file.bin");
        assert_eq!(
            classify_paired_leaf_comparison(Comparison::Equal, rel, false).unwrap(),
            PairedLeafVerdict::Equal
        );
        assert_eq!(
            classify_paired_leaf_comparison(Comparison::Different, rel, false).unwrap(),
            PairedLeafVerdict::Different
        );
        assert_eq!(
            classify_paired_leaf_comparison(Comparison::NotAssessed, rel, true).unwrap(),
            PairedLeafVerdict::NotAssessed
        );

        for (verdict, needle) in [
            (
                Comparison::Unsupported { code: 42 },
                "unsupported comparison",
            ),
            (Comparison::Unresolved { code: 7 }, "unresolved comparison"),
            (Comparison::NotAssessed, "not assessed"),
        ] {
            let err =
                classify_paired_leaf_comparison(verdict, rel, false).expect_err("must fail closed");
            assert_eq!(err.kind, EffectErrorKind::Unsupported);
            assert_eq!(err.stage, "prepare");
            assert_eq!(err.relative, rel);
            assert!(
                err.message.contains(needle),
                "unexpected message: {}",
                err.message
            );
        }

        // Unsupported and Unresolved MUST remain strictly fail-closed even when allow_not_assessed == true!
        for (verdict, needle) in [
            (
                Comparison::Unsupported { code: 42 },
                "unsupported comparison",
            ),
            (Comparison::Unresolved { code: 7 }, "unresolved comparison"),
        ] {
            let err = classify_paired_leaf_comparison(verdict, rel, true).expect_err(
                "Unsupported/Unresolved must fail closed even when allow_not_assessed is true",
            );
            assert_eq!(err.kind, EffectErrorKind::Unsupported);
            assert_eq!(err.stage, "prepare");
            assert_eq!(err.relative, rel);
            assert!(
                err.message.contains(needle),
                "unexpected message: {}",
                err.message
            );
        }
    }

    #[test]
    fn validate_sharing_policy_enforces_exclusions_backend_and_conditional_preview() {
        let rel = Path::new("dir");
        let active_policies = [
            SharingPolicy::BestEffortShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            },
            SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            },
        ];

        assert!(!SharingPolicy::Disabled.is_enabled());
        assert!(!SharingPolicy::Disabled.verifies_repairs());
        assert!(active_policies[0].is_enabled());
        assert!(!active_policies[0].verifies_repairs());
        assert!(active_policies[1].is_enabled());
        assert!(active_policies[1].verifies_repairs());

        // Disabled is always valid regardless of renew_equal_files, copy_policy, or backend availability.
        for renew in [false, true] {
            for cp in [
                None,
                Some(CopyPolicy::Copy),
                Some(CopyPolicy::ReflinkOrCopy),
                Some(CopyPolicy::ReflinkRequired),
            ] {
                let status =
                    validate_sharing_policy(SharingPolicy::Disabled, renew, cp, rel).unwrap();
                assert_eq!(status, SharingValidation::Disabled);
                assert!(!status.is_conditional());
                assert!(status.conditional_note().is_none());
            }
        }

        // EnsurePrivateInode: pure-metadata, zero-FIEMAP privacy mode works regardless of
        // CopyPolicy or pair_sharing_backend_available(), while still rejecting renew_equal_files.
        assert!(SharingPolicy::EnsurePrivateInode.is_enabled());
        assert!(!SharingPolicy::EnsurePrivateInode.requires_extent_backend());
        assert!(!SharingPolicy::EnsurePrivateInode.requires_reflink());
        assert!(SharingPolicy::EnsurePrivateInode.verifies_repairs());
        assert!(SharingPolicy::EnsurePrivateInode.require_private_inode());
        assert_eq!(
            SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            }
            .mode_label(),
            "verify-repaired"
        );
        assert_eq!(
            SharingPolicy::EnsurePrivateInode.mode_label(),
            "ensure-private-inode"
        );
        let err = validate_sharing_policy(
            SharingPolicy::EnsurePrivateInode,
            true,
            Some(CopyPolicy::Copy),
            rel,
        )
        .unwrap_err();
        assert_eq!(err.kind, EffectErrorKind::InvalidChoice);
        for cp in [
            None,
            Some(CopyPolicy::Copy),
            Some(CopyPolicy::ReflinkOrCopy),
            Some(CopyPolicy::ReflinkRequired),
        ] {
            let res = validate_sharing_policy(SharingPolicy::EnsurePrivateInode, false, cp, rel);
            if inode_privacy_backend_available() {
                let status = res.unwrap();
                assert_eq!(status, SharingValidation::Ready, "{cp:?}");
                assert!(!status.is_conditional(), "{cp:?}");
                assert!(status.conditional_note().is_none(), "{cp:?}");
            } else {
                let err = res.unwrap_err();
                assert_eq!(err.kind, EffectErrorKind::Unsupported, "{cp:?}");
                assert_eq!(err.stage, "sharing", "{cp:?}");
            }
        }

        for policy in active_policies {
            // renew_equal_files + active SharingPolicy -> InvalidChoice (checked before backend availability).
            let err = validate_sharing_policy(policy, true, Some(CopyPolicy::ReflinkRequired), rel)
                .unwrap_err();
            assert_eq!(err.kind, EffectErrorKind::InvalidChoice, "{policy:?}");
            assert_eq!(err.stage, "select", "{policy:?}");

            // Non-ReflinkRequired copy policies -> InvalidChoice (checked before backend availability).
            for cp in [CopyPolicy::Copy, CopyPolicy::ReflinkOrCopy] {
                let err = validate_sharing_policy(policy, false, Some(cp), rel).unwrap_err();
                assert_eq!(
                    err.kind,
                    EffectErrorKind::InvalidChoice,
                    "{policy:?} {cp:?}"
                );
                assert_eq!(err.stage, "select", "{policy:?} {cp:?}");
            }

            // Backend availability determines ReflinkRequired / None preview outcomes.
            if pair_sharing_backend_available() {
                let ready =
                    validate_sharing_policy(policy, false, Some(CopyPolicy::ReflinkRequired), rel)
                        .unwrap();
                assert_eq!(ready, SharingValidation::Ready, "{policy:?}");
                assert!(!ready.is_conditional(), "{policy:?}");
                assert!(ready.conditional_note().is_none(), "{policy:?}");

                let conditional = validate_sharing_policy(policy, false, None, rel).unwrap();
                assert_eq!(
                    conditional,
                    SharingValidation::ConditionalCopyPolicy,
                    "{policy:?}"
                );
                assert!(conditional.is_conditional(), "{policy:?}");
                assert!(conditional.conditional_note().is_some(), "{policy:?}");
            } else {
                for cp in [Some(CopyPolicy::ReflinkRequired), None] {
                    let err = validate_sharing_policy(policy, false, cp, rel).unwrap_err();
                    assert_eq!(err.kind, EffectErrorKind::Unsupported, "{policy:?} {cp:?}");
                    assert_eq!(err.stage, "sharing", "{policy:?} {cp:?}");
                }
            }
        }
    }

    #[test]
    fn evaluate_pair_sharing_separates_privacy_verdict_unknowns_and_fails_closed_on_unavailable_backend()
     {
        let rel = Path::new("cache/item.bin");

        // Disabled never renews or fails even if given an unshared/unavailable observation.
        let disabled = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::BackendUnavailable),
                inode: InodeRelation::SameInode,
            },
            SharingPolicy::Disabled,
            rel,
        )
        .unwrap();
        assert_eq!(disabled, EqualFileSharingDecision::Disabled);
        assert_eq!(disabled.renew_reason(), None);
        assert_eq!(disabled.observed(), None);
        assert_eq!(disabled.inode_relation(), None);

        // EnsurePrivateInode evaluates inode privacy directly and NEVER fails on BackendUnavailable.
        for (inode, expected_unsat, expected_reason) in [
            (
                InodeRelation::SameInode,
                true,
                Some("privatize_shared_inode"),
            ),
            (
                InodeRelation::DistinctMultiplyLinkedInode,
                true,
                Some("privatize_shared_inode"),
            ),
            (InodeRelation::DistinctPrivateInode, false, None),
        ] {
            let d_meta = evaluate_inode_privacy(inode, rel).unwrap();
            let d_pair = evaluate_pair_sharing(
                PairSharing {
                    verdict: SharingVerdict::Unknown(SharingUnknownReason::BackendUnavailable),
                    inode,
                },
                SharingPolicy::EnsurePrivateInode,
                rel,
            )
            .unwrap();
            assert_eq!(d_pair, d_meta);
            assert_eq!(d_pair.renew_reason(), expected_reason);
            assert_eq!(d_pair.observed(), None);
            assert_eq!(d_pair.inode_relation(), Some(inode));
            if expected_unsat {
                let plan =
                    SharingRenewalPlan::from_decision(d_pair, SharingPolicy::EnsurePrivateInode)
                        .unwrap();
                assert!(plan.privacy_repair);
                assert!(!plan.sharing_repair);
                assert!(plan.require_private_inode);
                assert!(!plan.require_shared_extents);
                assert!(!plan.requires_reflink);
                assert!(plan.verify_after_install);
                assert!(!plan.verify_extents);
            } else {
                assert!(
                    SharingRenewalPlan::from_decision(d_pair, SharingPolicy::EnsurePrivateInode)
                        .is_none()
                );
            }
        }

        // BackendUnavailable MUST fail closed with Unsupported for EVERY inode relation and policy variant.
        for inode in [
            InodeRelation::SameInode,
            InodeRelation::DistinctMultiplyLinkedInode,
            InodeRelation::DistinctPrivateInode,
        ] {
            for require_private_inode in [false, true] {
                for on_unknown in [UnknownSharingAction::Keep, UnknownSharingAction::Renew] {
                    let err = evaluate_pair_sharing(
                        PairSharing {
                            verdict: SharingVerdict::Unknown(
                                SharingUnknownReason::BackendUnavailable,
                            ),
                            inode,
                        },
                        SharingPolicy::VerifyRepairedShared {
                            require_private_inode,
                            on_unknown,
                        },
                        rel,
                    )
                    .unwrap_err();
                    assert_eq!(err.kind, EffectErrorKind::Unsupported);
                    assert_eq!(err.stage, "sharing");
                    assert_eq!(err.relative, rel);
                }
            }
        }

        // Inode privacy triggers SameInode and LinkedTarget distinctly when require_private_inode is true.
        let private_keep = SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Keep,
        };
        let same_inode_pair = PairSharing {
            verdict: SharingVerdict::FullyShared { shared_bytes: 8192 },
            inode: InodeRelation::SameInode,
        };
        let d_same = evaluate_pair_sharing(same_inode_pair, private_keep, rel).unwrap();
        assert_eq!(
            d_same,
            EqualFileSharingDecision::Evaluated {
                observed: same_inode_pair,
                privacy_unsatisfied: true,
                action: SharingSlotAction::Renew(SharingRenewalTrigger::SameInode),
            }
        );
        assert_eq!(d_same.renew_reason(), Some("privatize_shared_inode"));

        let linked_pair = PairSharing {
            verdict: SharingVerdict::FullyShared { shared_bytes: 8192 },
            inode: InodeRelation::DistinctMultiplyLinkedInode,
        };
        let d_linked = evaluate_pair_sharing(linked_pair, private_keep, rel).unwrap();
        assert_eq!(
            d_linked,
            EqualFileSharingDecision::Evaluated {
                observed: linked_pair,
                privacy_unsatisfied: true,
                action: SharingSlotAction::Renew(SharingRenewalTrigger::LinkedTarget),
            }
        );
        assert_eq!(d_linked.renew_reason(), Some("privatize_shared_inode"));

        // When require_private_inode is false, SameInode + FullyShared is Kept.
        let shared_only_keep = SharingPolicy::VerifyRepairedShared {
            require_private_inode: false,
            on_unknown: UnknownSharingAction::Keep,
        };
        let d_same_allowed = evaluate_pair_sharing(same_inode_pair, shared_only_keep, rel).unwrap();
        assert_eq!(
            d_same_allowed,
            EqualFileSharingDecision::Evaluated {
                observed: same_inode_pair,
                privacy_unsatisfied: false,
                action: SharingSlotAction::Keep,
            }
        );
        assert_eq!(d_same_allowed.renew_reason(), None);

        // Private FullyShared and Vacuous verdicts are Kept.
        for verdict in [
            SharingVerdict::FullyShared {
                shared_bytes: 16384,
            },
            SharingVerdict::VacuousEmpty,
            SharingVerdict::VacuousSparseHoles,
        ] {
            let pair = PairSharing {
                verdict,
                inode: InodeRelation::DistinctPrivateInode,
            };
            let d = evaluate_pair_sharing(pair, private_keep, rel).unwrap();
            assert_eq!(
                d,
                EqualFileSharingDecision::Evaluated {
                    observed: pair,
                    privacy_unsatisfied: false,
                    action: SharingSlotAction::Keep,
                }
            );
            assert_eq!(d.renew_reason(), None);
        }

        // NotFullyShared renews with repair_btrfs_sharing.
        let unshared = PairSharing {
            verdict: SharingVerdict::NotFullyShared {
                shared_bytes: 4096,
                unshared_bytes: 12288,
            },
            inode: InodeRelation::DistinctPrivateInode,
        };
        let d_unshared = evaluate_pair_sharing(unshared, private_keep, rel).unwrap();
        assert_eq!(
            d_unshared,
            EqualFileSharingDecision::Evaluated {
                observed: unshared,
                privacy_unsatisfied: false,
                action: SharingSlotAction::Renew(SharingRenewalTrigger::NotFullyShared {
                    shared_bytes: 4096,
                    unshared_bytes: 12288,
                }),
            }
        );
        assert_eq!(d_unshared.renew_reason(), Some("repair_btrfs_sharing"));

        // Runtime Unknowns respect on_unknown Keep vs Renew while keeping observed verdict intact.
        let private_renew = SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Renew,
        };
        for reason in [
            SharingUnknownReason::Inline,
            SharingUnknownReason::EncodedOrCompressed,
            SharingUnknownReason::DelallocOrUnwritten,
            SharingUnknownReason::DifferentLayoutDomain,
            SharingUnknownReason::UnsupportedMapping,
            SharingUnknownReason::UnresolvedMapping,
        ] {
            let pair = PairSharing {
                verdict: SharingVerdict::Unknown(reason),
                inode: InodeRelation::DistinctPrivateInode,
            };
            let d_keep = evaluate_pair_sharing(pair, private_keep, rel).unwrap();
            assert_eq!(
                d_keep,
                EqualFileSharingDecision::Evaluated {
                    observed: pair,
                    privacy_unsatisfied: false,
                    action: SharingSlotAction::Keep,
                }
            );
            assert_eq!(d_keep.renew_reason(), None);

            let d_renew = evaluate_pair_sharing(pair, private_renew, rel).unwrap();
            assert_eq!(
                d_renew,
                EqualFileSharingDecision::Evaluated {
                    observed: pair,
                    privacy_unsatisfied: false,
                    action: SharingSlotAction::Renew(SharingRenewalTrigger::Unknown(reason)),
                }
            );
            assert_eq!(d_renew.renew_reason(), Some("repair_unknown_sharing"));
        }
    }

    #[test]
    fn sharing_accounting_records_verdicts_logical_bytes_unknown_reasons_and_privacy_separately() {
        let mut acc = SharingAccounting::default();
        assert!(acc.is_empty());

        // Disabled & NotApplicable are no-ops.
        acc.record_observation(EqualFileSharingDecision::Disabled, 4096);
        acc.record_observation(EqualFileSharingDecision::NotApplicable, 4096);
        assert!(acc.is_empty());

        let policy = SharingPolicy::VerifyRepairedShared {
            require_private_inode: true,
            on_unknown: UnknownSharingAction::Keep,
        };
        let rel = Path::new("f");

        // 1. FullyShared + DistinctPrivateInode (16 KiB)
        let d1 = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::FullyShared {
                    shared_bytes: 16384,
                },
                inode: InodeRelation::DistinctPrivateInode,
            },
            policy,
            rel,
        )
        .unwrap();
        acc.record_observation(d1, 16384);

        // 2. Partial NotFullyShared (12 KiB shared, 4 KiB unshared) + DistinctPrivateInode
        let d2 = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 12288,
                    unshared_bytes: 4096,
                },
                inode: InodeRelation::DistinctPrivateInode,
            },
            policy,
            rel,
        )
        .unwrap();
        acc.record_observation(d2, 16384);

        // 3. FullyShared + SameInode (8 KiB) -> privacy issue, NOT a sharing-extent negative!
        let d3 = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::FullyShared { shared_bytes: 8192 },
                inode: InodeRelation::SameInode,
            },
            policy,
            rel,
        )
        .unwrap();
        acc.record_observation(d3, 8192);
        let plan3 = SharingRenewalPlan::from_decision(d3, policy).unwrap();
        assert!(plan3.privacy_repair);
        assert!(!plan3.sharing_repair);

        // 4. NotFullyShared + DistinctMultiplyLinkedInode (0 shared, 4096 unshared) -> BOTH privacy and sharing!
        let d4 = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::NotFullyShared {
                    shared_bytes: 0,
                    unshared_bytes: 4096,
                },
                inode: InodeRelation::DistinctMultiplyLinkedInode,
            },
            policy,
            rel,
        )
        .unwrap();
        acc.record_observation(d4, 4096);
        let plan4 = SharingRenewalPlan::from_decision(d4, policy).unwrap();
        assert!(plan4.privacy_repair);
        assert!(plan4.sharing_repair);

        // 5. Vacuous empty (0 B) and vacuous sparse (64 KiB) kept strictly separate from shared data.
        let d5 = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::VacuousEmpty,
                inode: InodeRelation::DistinctPrivateInode,
            },
            policy,
            rel,
        )
        .unwrap();
        acc.record_observation(d5, 0);
        let d6 = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::VacuousSparseHoles,
                inode: InodeRelation::DistinctPrivateInode,
            },
            policy,
            rel,
        )
        .unwrap();
        acc.record_observation(d6, 65536);

        // 6. Unknown(Inline, 64 B) kept + Unknown(EncodedOrCompressed, 8192 B) kept.
        let d7 = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::Inline),
                inode: InodeRelation::DistinctPrivateInode,
            },
            policy,
            rel,
        )
        .unwrap();
        acc.record_observation(d7, 64);
        let d8 = evaluate_pair_sharing(
            PairSharing {
                verdict: SharingVerdict::Unknown(SharingUnknownReason::EncodedOrCompressed),
                inode: InodeRelation::DistinctPrivateInode,
            },
            policy,
            rel,
        )
        .unwrap();
        acc.record_observation(d8, 8192);

        assert_eq!(acc.observation_probes, 8);
        assert_eq!(acc.observed_fully_shared_files, 2);
        assert_eq!(acc.observed_fully_shared_bytes, 16384 + 8192);
        assert_eq!(acc.observed_not_fully_shared_files, 2);
        assert_eq!(acc.observed_not_fully_shared_shared_bytes, 12288);
        assert_eq!(acc.observed_not_fully_shared_unshared_bytes, 4096 + 4096);
        assert_eq!(acc.observed_vacuous_files, 2);
        assert_eq!(acc.observed_vacuous_empty_files, 1);
        assert_eq!(acc.observed_vacuous_sparse_files, 1);
        assert_eq!(acc.observed_vacuous_sparse_bytes, 65536);
        assert_eq!(acc.observed_unknown_files, 2);
        assert_eq!(acc.observed_unknown_bytes, 64 + 8192);
        assert_eq!(
            acc.observed_unknown_by_reason.inline,
            SharingUnknownCount {
                files: 1,
                bytes: 64
            }
        );
        assert_eq!(
            acc.observed_unknown_by_reason.encoded_or_compressed,
            SharingUnknownCount {
                files: 1,
                bytes: 8192
            }
        );
        assert_eq!(acc.unknown_kept_files, 2);
        assert_eq!(acc.unknown_kept_bytes, 64 + 8192);
        assert_eq!(acc.observed_same_inode_files, 1);
        assert_eq!(acc.observed_linked_target_files, 1);

        let mut merged = SharingAccounting::default();
        merged.merge_from(&acc);
        assert_eq!(merged, acc);

        // Pure-metadata PrivacyEvaluated records SameInode / LinkedTarget without incrementing
        // FIEMAP observation_probes, and leaves already-private accounting empty.
        let mut priv_acc = SharingAccounting::default();
        priv_acc.record_observation(
            evaluate_inode_privacy(InodeRelation::DistinctPrivateInode, rel).unwrap(),
            64,
        );
        assert!(priv_acc.is_empty());
        priv_acc.record_observation(
            evaluate_inode_privacy(InodeRelation::DistinctMultiplyLinkedInode, rel).unwrap(),
            63,
        );
        priv_acc.record_observation(
            evaluate_inode_privacy(InodeRelation::SameInode, rel).unwrap(),
            64,
        );
        assert!(!priv_acc.is_empty());
        assert_eq!(priv_acc.observation_probes, 0);
        assert_eq!(priv_acc.observed_linked_target_files, 1);
        assert_eq!(priv_acc.observed_same_inode_files, 1);
    }

    #[test]
    fn unavailable_inode_privacy_fails_closed_across_validation_and_evaluators() {
        let rel = Path::new("cache/item.bin");

        // 1. evaluate_inode_privacy(InodeRelation::Unavailable) fails closed with Unsupported.
        let err = evaluate_inode_privacy(InodeRelation::Unavailable, rel).unwrap_err();
        assert_eq!(err.kind, EffectErrorKind::Unsupported);
        assert_eq!(err.stage, "sharing");
        assert_eq!(err.relative, rel);

        // 2. evaluate_pair_sharing with InodeRelation::Unavailable fails closed when privacy is required.
        let unavailable_pair = PairSharing {
            verdict: SharingVerdict::FullyShared { shared_bytes: 8192 },
            inode: InodeRelation::Unavailable,
        };
        for policy in [
            SharingPolicy::EnsurePrivateInode,
            SharingPolicy::BestEffortShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            },
            SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            },
        ] {
            let err = evaluate_pair_sharing(unavailable_pair, policy, rel).unwrap_err();
            assert_eq!(err.kind, EffectErrorKind::Unsupported, "{policy:?}");
            assert_eq!(err.stage, "sharing", "{policy:?}");
        }

        // When require_private_inode == false, extent-sharing evaluation does not require inode privacy.
        let shared_only = evaluate_pair_sharing(
            unavailable_pair,
            SharingPolicy::VerifyRepairedShared {
                require_private_inode: false,
                on_unknown: UnknownSharingAction::Keep,
            },
            rel,
        )
        .unwrap();
        assert_eq!(
            shared_only,
            EqualFileSharingDecision::Evaluated {
                observed: unavailable_pair,
                privacy_unsatisfied: false,
                action: SharingSlotAction::Keep,
            }
        );

        // 3. Simulated non-Unix validation (`inode_privacy_available = false`):
        //    - Disabled still succeeds.
        assert_eq!(
            validate_sharing_policy_with_backends(
                SharingPolicy::Disabled,
                false,
                Some(CopyPolicy::Copy),
                rel,
                false,
                false,
            )
            .unwrap(),
            SharingValidation::Disabled
        );

        //    - EnsurePrivateInode fails pre-mutation with Unsupported under EVERY CopyPolicy.
        for cp in [
            None,
            Some(CopyPolicy::Copy),
            Some(CopyPolicy::ReflinkOrCopy),
            Some(CopyPolicy::ReflinkRequired),
        ] {
            let err = validate_sharing_policy_with_backends(
                SharingPolicy::EnsurePrivateInode,
                false,
                cp,
                rel,
                false,
                true,
            )
            .unwrap_err();
            assert_eq!(err.kind, EffectErrorKind::Unsupported, "{cp:?}");
            assert_eq!(err.stage, "sharing", "{cp:?}");
        }

        //    - Extent-sharing policies with require_private_inode: true fail with Unsupported
        //      even when extent_backend_available is true, while bad CopyPolicy still yields InvalidChoice.
        for policy in [
            SharingPolicy::BestEffortShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            },
            SharingPolicy::VerifyRepairedShared {
                require_private_inode: true,
                on_unknown: UnknownSharingAction::Keep,
            },
        ] {
            let bad_cp = validate_sharing_policy_with_backends(
                policy,
                false,
                Some(CopyPolicy::Copy),
                rel,
                false,
                true,
            )
            .unwrap_err();
            assert_eq!(bad_cp.kind, EffectErrorKind::InvalidChoice, "{policy:?}");

            for cp in [None, Some(CopyPolicy::ReflinkRequired)] {
                let err =
                    validate_sharing_policy_with_backends(policy, false, cp, rel, false, true)
                        .unwrap_err();
                assert_eq!(err.kind, EffectErrorKind::Unsupported, "{policy:?} {cp:?}");
                assert_eq!(err.stage, "sharing", "{policy:?} {cp:?}");
            }
        }

        //    - Extent-sharing policy with require_private_inode: false succeeds when extent backend is available.
        assert_eq!(
            validate_sharing_policy_with_backends(
                SharingPolicy::VerifyRepairedShared {
                    require_private_inode: false,
                    on_unknown: UnknownSharingAction::Keep,
                },
                false,
                Some(CopyPolicy::ReflinkRequired),
                rel,
                false,
                true,
            )
            .unwrap(),
            SharingValidation::Ready
        );
    }
}
