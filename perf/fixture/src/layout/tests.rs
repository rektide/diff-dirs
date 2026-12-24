use super::*;
use inventory::{FileEvidence, Inventory, Options};
use std::collections::BTreeMap;

const S: u64 = 4096;
fn extent(logical: u64, physical: u64, length: u64, flags: u32) -> RawExtent {
    RawExtent {
        logical,
        physical,
        length,
        flags,
    }
}
fn observation(eof: u64, scope: Scope, pages: Vec<Vec<RawExtent>>) -> Observation {
    let domain = Domain {
        boot_id: "test-boot".into(),
        unique_mount_id: 900,
        filesystem_id: [42; 16],
        sector_size: S as u32,
    };
    let binding = ObjectBinding {
        domain,
        subvolume_id: 5,
        subvolume_uuid: [0; 16],
        inode: 100,
        device: 11,
        size: eof,
        mode: 0o100644,
        mtime_seconds: 1700000000,
        mtime_nanoseconds: 0,
        ctime_seconds: 1700000001,
        ctime_nanoseconds: 0,
    };
    let mut o = Observation::new(Path::new("synthetic"), scope, Limits::default());
    o.filesystem_type = Some(0x9123683e);
    o.size = Some(eof);
    o.before = Some(binding.clone());
    o.after = Some(binding);
    for extents in pages {
        let raw = RawPage {
            start: o.coverage_end,
            length: scope.end(eof).saturating_sub(o.coverage_end),
            input_flags: SYNC,
            output_flags: SYNC,
            capacity: 256,
            reported_extents: extents.len() as u32,
            extents,
        };
        match reference::page_coverage(&raw, o.coverage_end, scope.end(eof)) {
            Ok((next, _)) => o.coverage_end = next,
            Err(issue) => o.terminal = Some(issue),
        }
        o.pages.push(raw);
    }
    o
}
fn one(eof: u64, extents: Vec<RawExtent>) -> Observation {
    observation(eof, Scope::Full, vec![extents])
}

#[test]
fn layout_reference_ignores_segmentation_pages_and_incidental_flags() {
    let a = one(
        5 * S - 7,
        vec![
            extent(0, 100 * S, 3 * S, 0),
            extent(4 * S, 200 * S, S, LAST),
        ],
    );
    let mut b = observation(
        5 * S - 7,
        Scope::Full,
        vec![
            vec![extent(0, 100 * S, S, SHARED)],
            vec![extent(S, 101 * S, 2 * S, 0)],
            vec![extent(4 * S, 200 * S, S, LAST | SHARED)],
        ],
    );
    b.before.as_mut().unwrap().subvolume_id = 777;
    b.before.as_mut().unwrap().device = 22;
    b.before.as_mut().unwrap().inode = 100; // Same inode number in another root is not the same object.
    b.after = b.before.clone();
    assert_eq!(relation(&a, &b, Scope::Full), Relation::Equal);
    assert_eq!(
        relation(&a, &b, Scope::Prefix { end: 2 * S }),
        Relation::PrefixMatch {
            coverage_end: 2 * S,
            full_follow_up_required: true
        }
    );
    assert_eq!(
        relation(&a, &b, Scope::Prefix { end: 8 * S }),
        Relation::Equal
    );
    let mut changed_domain = b.clone();
    changed_domain
        .before
        .as_mut()
        .unwrap()
        .domain
        .unique_mount_id += 1;
    changed_domain.after = changed_domain.before.clone();
    assert!(matches!(
        relation(&a, &changed_domain, Scope::Full),
        Relation::Unsupported {
            issue: Issue {
                reason: Reason::DomainMismatch,
                ..
            }
        }
    ));
    changed_domain = b;
    changed_domain.before.as_mut().unwrap().domain.boot_id = "other-boot".into();
    changed_domain.after = changed_domain.before.clone();
    assert!(matches!(
        relation(&a, &changed_domain, Scope::Full),
        Relation::Unsupported { .. }
    ));
}

#[test]
fn layout_reference_holes_eof_and_empty_are_explicit() {
    let hole = one(8 * S, vec![]);
    let mapped = one(8 * S, vec![extent(3 * S, 100 * S, S, LAST)]);
    assert_eq!(hole.coverage_end, 8 * S);
    assert_eq!(relation(&hole, &hole, Scope::Full), Relation::Equal);
    assert_eq!(
        relation(&hole, &mapped, Scope::Full),
        Relation::Different {
            offset: 3 * S,
            difference: Difference::HoleVersusMapped
        }
    );
    let empty = observation(0, Scope::Full, vec![]);
    assert_eq!(relation(&empty, &empty, Scope::Full), Relation::Equal);
    assert_eq!(
        relation(&hole, &empty, Scope::Full),
        Relation::Different {
            offset: 0,
            difference: Difference::Length
        }
    );
    let missing = observation(8 * S, Scope::Full, vec![]);
    assert!(matches!(
        relation(&missing, &missing, Scope::Full),
        Relation::Unresolved {
            issue: Issue {
                reason: Reason::IncompleteCoverage,
                ..
            }
        }
    ));
}

#[test]
fn layout_reference_partial_observation_never_upgrades_prefix_match() {
    let a = one(
        16 * S,
        vec![
            extent(0, 100 * S, 4 * S, 0),
            extent(8 * S, 200 * S, 8 * S, LAST),
        ],
    );
    let b = one(
        16 * S,
        vec![
            extent(0, 100 * S, 4 * S, SHARED),
            extent(8 * S, 300 * S, 8 * S, LAST),
        ],
    );
    assert_eq!(
        relation(&a, &b, Scope::Prefix { end: 4 * S }),
        Relation::PrefixMatch {
            coverage_end: 4 * S,
            full_follow_up_required: true
        }
    );
    assert_eq!(
        relation(&a, &b, Scope::Full),
        Relation::Different {
            offset: 8 * S,
            difference: Difference::Address
        }
    );
    // A single returned extent can straddle a requested prefix by a long way.
    let prefix = observation(
        16 * S,
        Scope::Prefix { end: 4 * S },
        vec![vec![extent(0, 100 * S, 16 * S, LAST)]],
    );
    assert_eq!(prefix.coverage_end, 4 * S);
    assert_eq!(
        relation(&prefix, &prefix, Scope::Prefix { end: 4 * S }),
        Relation::PrefixMatch {
            coverage_end: 4 * S,
            full_follow_up_required: true
        }
    );
    assert!(matches!(
        relation(&prefix, &prefix, Scope::Full),
        Relation::Unresolved { .. }
    ));
    let mut bounded = observation(
        16 * S,
        Scope::Full,
        vec![vec![extent(0, 100 * S, 4 * S, 0)]],
    );
    bounded.terminal = Some(Issue::unresolved(Reason::PageLimit, 4 * S, "bounded test"));
    assert!(matches!(
        relation(&bounded, &bounded, Scope::Full),
        Relation::Unresolved {
            issue: Issue {
                reason: Reason::PageLimit,
                ..
            }
        }
    ));
    assert!(matches!(
        relation(&bounded, &bounded, Scope::Prefix { end: 4 * S }),
        Relation::PrefixMatch { .. }
    ));
    bounded.pages[0].extents[0].physical += S;
    assert!(matches!(
        relation(&a, &bounded, Scope::Full),
        Relation::Different {
            offset: 0,
            difference: Difference::Address
        }
    ));
}

#[test]
fn layout_reference_flags_and_unsupported_suffix_keep_ordered_meaning() {
    for flag in [
        ENCODED, 0x80, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x40000000,
    ] {
        let a = one(
            16 * S,
            vec![
                extent(0, 100 * S, 4 * S, 0),
                extent(4 * S, 200 * S, 12 * S, flag | LAST),
            ],
        );
        assert!(matches!(
            relation(&a, &a, Scope::Full),
            Relation::Unsupported {
                issue: Issue {
                    reason: Reason::UnsupportedFlags,
                    ..
                }
            }
        ));
        assert!(matches!(
            relation(&a, &a, Scope::Prefix { end: 4 * S }),
            Relation::PrefixMatch { .. }
        ));
        let mut b = a.clone();
        b.pages[0].extents[0].physical += S;
        assert!(matches!(
            relation(&a, &b, Scope::Full),
            Relation::Different {
                offset: 0,
                difference: Difference::Address
            }
        ));
    }
    for flag in [UNKNOWN, DELALLOC, UNKNOWN | DELALLOC | ENCODED] {
        let a = one(S, vec![extent(0, 0, S, flag | LAST)]);
        assert!(matches!(
            relation(&a, &a, Scope::Full),
            Relation::Unresolved {
                issue: Issue {
                    reason: Reason::PendingAllocation,
                    ..
                }
            }
        ));
    }
    let a = one(S, vec![extent(0, 100 * S + 1, S, LAST)]);
    assert!(matches!(
        relation(&a, &a, Scope::Full),
        Relation::Unsupported {
            issue: Issue {
                reason: Reason::UnalignedExtent,
                ..
            }
        }
    ));
}

#[test]
fn layout_reference_malformed_ranges_and_observed_changes_are_not_equal() {
    for raw in [
        vec![extent(0, S, 0, LAST)],
        vec![extent(u64::MAX - 7, S, 16, LAST)],
        vec![extent(0, 100 * S, 2 * S, 0), extent(S, 200 * S, S, LAST)],
        vec![extent(0, u64::MAX - (S - 1), S, LAST)],
    ] {
        let a = one(2 * S, raw);
        assert!(matches!(
            relation(&a, &a, Scope::Full),
            Relation::Unresolved { .. }
        ));
    }
    let mut a = one(S, vec![extent(0, S, S, LAST)]);
    a.after.as_mut().unwrap().inode += 1;
    a.terminal = Some(Issue::unresolved(
        Reason::ObservedChange,
        0,
        "test replacement",
    ));
    assert!(matches!(
        relation(&a, &a, Scope::Full),
        Relation::Unresolved {
            issue: Issue {
                reason: Reason::ObservedChange,
                ..
            }
        }
    ));
    let mut a = one(S, vec![extent(0, S, S, LAST)]);
    a.pages[0].reported_extents = 257;
    a.coverage_end = 0;
    assert!(matches!(
        relation(&a, &a, Scope::Full),
        Relation::Unresolved { .. }
    ));
    let mut a = observation(
        4 * S,
        Scope::Full,
        vec![vec![extent(0, S, S, 0)], vec![extent(0, S, S, LAST)]],
    );
    a.coverage_end = S;
    assert!(matches!(
        relation(&a, &a, Scope::Full),
        Relation::Unresolved {
            issue: Issue {
                reason: Reason::NoProgress,
                ..
            }
        }
    ));
}

fn inventory(o: Observation) -> Inventory {
    Inventory {
        schema: inventory::INVENTORY_SCHEMA.into(),
        profile: PROFILE.into(),
        fixture_root: "/synthetic".into(),
        ready_identity: "same-logical-ready-identity".into(),
        plan_sha256: "plan".into(),
        kernel: "test".into(),
        mount_namespace: "test".into(),
        options: Options::default(),
        files: BTreeMap::from([(
            "source/file".into(),
            FileEvidence::Observed {
                observation: Box::new(o),
            },
        )]),
        references: vec![],
        coverage: Default::default(),
        acquisition_ns: 0,
    }
}

#[test]
fn layout_stable_starts_require_domain_and_supported_mapping_not_only_ready() {
    let a = inventory(one(16 * S, vec![extent(0, 100 * S, 16 * S, LAST)]));
    let mut b = a.clone();
    assert!(inventory::stable(&a, &b).unwrap().complete_and_stable());
    let FileEvidence::Observed { observation } = b.files.get_mut("source/file").unwrap() else {
        unreachable!()
    };
    observation.pages[0].extents[0].physical += S;
    assert_eq!(a.ready_identity, b.ready_identity);
    assert_eq!(inventory::stable(&a, &b).unwrap().changed.len(), 1);
    let mut changing = a.clone();
    let FileEvidence::Observed {
        observation: observed,
    } = changing.files.get_mut("source/file").unwrap()
    else {
        unreachable!()
    };
    observed.after.as_mut().unwrap().inode += 1;
    observed.terminal = Some(Issue::unresolved(
        Reason::ObservedChange,
        0,
        "detected during acquisition",
    ));
    assert_eq!(inventory::stable(&a, &changing).unwrap().changed.len(), 1);
    let mut b = a.clone();
    let FileEvidence::Observed { observation } = b.files.get_mut("source/file").unwrap() else {
        unreachable!()
    };
    observation.before.as_mut().unwrap().domain.unique_mount_id += 1;
    observation.after = observation.before.clone();
    assert_eq!(inventory::stable(&a, &b).unwrap().changed.len(), 1);
    let b = inventory(one(
        16 * S,
        vec![extent(0, 100 * S, 16 * S, LAST | ENCODED)],
    ));
    assert_eq!(inventory::stable(&b, &b).unwrap().uncertified.len(), 1);
    let b = inventory(self::observation(
        16 * S,
        Scope::Prefix { end: S },
        vec![vec![extent(0, 100 * S, 16 * S, LAST)]],
    ));
    assert!(!inventory::stable(&b, &b).unwrap().complete_and_stable());
}

#[test]
fn global_proof_failures_after_pages_never_certify_equality_or_stability() {
    let good = one(4 * S, vec![extent(0, 100 * S, 4 * S, LAST)]);
    // All global terminal reasons, not just UniqueMountId. Backend failures can
    // happen at admission, descriptor binding or the separate final-name query.
    for reason in [
        Reason::Platform,
        Reason::Filesystem,
        Reason::UniqueMountId,
        Reason::FilesystemIdentity,
        Reason::SubvolumeIdentity,
        Reason::BootIdentity,
        Reason::NotRegular,
        Reason::ObservedChange,
        Reason::DomainMismatch,
        Reason::ProfileMismatch,
        Reason::MissingBinding,
    ] {
        for scope in [Scope::Full, Scope::Prefix { end: S }] {
            let mut bad = observation(4 * S, scope, vec![vec![extent(0, 100 * S, 4 * S, LAST)]]);
            bad.terminal = Some(Issue {
                category: Category::Unsupported,
                reason,
                offset: 0,
                flags: None,
                detail: "global proof unavailable after complete requested pages".into(),
            });
            for (a, b) in [(&good, &bad), (&bad, &good), (&bad, &bad)] {
                assert!(
                    matches!(relation(a,b,scope), Relation::Unsupported { issue } if issue.reason == reason)
                );
            }
            let inventory = inventory(bad);
            let coverage = inventory::coverage(&inventory.files, scope);
            assert_eq!(coverage.full_supported_files, 0);
            assert_eq!(coverage.requested_scope_supported_files, 0);
            let stable = inventory::stable(&inventory, &inventory).unwrap();
            assert!(stable.stable_supported.is_empty());
            assert!(!stable.complete_and_stable());
        }
    }
    // Ordered map stops still permit an independently supported earlier mismatch,
    // or a matching requested prefix, but never a matching complete conclusion.
    let mut partial = observation(4 * S, Scope::Full, vec![vec![extent(0, 100 * S, S, 0)]]);
    partial.terminal = Some(Issue::unresolved(Reason::PageLimit, S, "later map stop"));
    assert!(matches!(
        relation(&partial, &good, Scope::Prefix { end: S }),
        Relation::PrefixMatch { .. }
    ));
    assert!(matches!(
        relation(&partial, &good, Scope::Full),
        Relation::Unresolved { .. }
    ));
    partial.pages[0].extents[0].physical += S;
    assert!(matches!(
        relation(&partial, &good, Scope::Full),
        Relation::Different { offset: 0, .. }
    ));
    let unsupported_suffix = one(
        4 * S,
        vec![
            extent(0, 100 * S, S, 0),
            extent(S, 200 * S, 3 * S, ENCODED | LAST),
        ],
    );
    assert!(matches!(
        relation(&unsupported_suffix, &good, Scope::Prefix { end: S }),
        Relation::PrefixMatch { .. }
    ));
    let mut different = good.clone();
    different.pages[0].extents[0].physical += S;
    assert!(matches!(
        relation(&unsupported_suffix, &different, Scope::Full),
        Relation::Different { offset: 0, .. }
    ));
}
