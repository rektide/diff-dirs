use std::ffi::OsStr;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use diff_dirs_tree_observe as observe;

use crate::acquire::{Acquire, Physical};
use crate::observation::{
    Available, DirectoryInput, EarlyHints, GroupLaneRequest, NameAdmission, ObservationCounters,
    ObservationPolicy, ObserveAll, PolicyError, RootAdmission, RootBinding, ShapeDecision,
    ShapeInput, SidePresence, Sides, SourceObservation, observe_group, observe_group_using,
};
use crate::test_support::{Fixture, file};
use crate::{
    Comparison, ComparisonRecipe, Demand, Error, Execution, Kind, ObservationResources, SideDemands,
};

struct FaultAcquire<'a> {
    inner: Physical<'a>,
    fail_links: AtomicBool,
    link_calls: AtomicU64,
    #[cfg(feature = "file-comparison")]
    fail_open_regular: AtomicBool,
}

impl<'a> FaultAcquire<'a> {
    fn new(resources: &'a ObservationResources) -> Self {
        Self {
            inner: Physical::new(resources),
            fail_links: AtomicBool::new(false),
            link_calls: AtomicU64::new(0),
            #[cfg(feature = "file-comparison")]
            fail_open_regular: AtomicBool::new(false),
        }
    }
}

impl Acquire for FaultAcquire<'_> {
    #[cfg(feature = "file-comparison")]
    fn open_regular(
        &self,
        path: &Path,
        expected: &Metadata,
    ) -> Result<observe::file::Observed<observe::file::RegularFile>, Error> {
        if self.fail_open_regular.load(Ordering::Relaxed) {
            return Ok(observe::file::Observed::Unresolved(
                observe::file::OBSERVED_CHANGE,
            ));
        }
        self.inner.open_regular(path, expected)
    }
    fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error> {
        self.inner.list(path)
    }
    fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error> {
        self.inner.metadata(entry)
    }
    fn root_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        self.inner.root_metadata(path)
    }
    fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        self.inner.path_metadata(path)
    }
    fn link(&self, path: &Path) -> Result<PathBuf, Error> {
        self.link_calls.fetch_add(1, Ordering::Relaxed);
        if self.fail_links.load(Ordering::Relaxed) {
            return Err(Error::Io {
                path: path.to_owned(),
                operation: "read symlink",
                source: std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "injected read_link failure",
                ),
            });
        }
        self.inner.link(path)
    }
}

/// Policy requesting donor `attributes` for both lanes, ZERO `literal_link` during initial observation.
struct AttrOnlyPolicy;

impl ObservationPolicy for AttrOnlyPolicy {
    type Context = ();

    fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
        Ok(RootAdmission::Enter {
            context: (),
            sides: Sides::BOTH,
        })
    }

    fn names(
        &self,
        _ctx: &(),
        _parent: &Path,
        _name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        NameAdmission::Observe
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let src_present = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(_))
        );
        let tgt_present = matches!(input.target_kind, Available::Present(_));
        Ok(ShapeDecision::compare(
            ComparisonRecipe::stat_key(),
            SideDemands {
                source: Demand {
                    attributes: src_present,
                    literal_link: false,
                    xattrs: None,
                },
                target: Demand {
                    attributes: tgt_present,
                    literal_link: false,
                    xattrs: None,
                },
            },
        ))
    }
}

#[cfg(unix)]
#[test]
fn acquisition_cell_cross_lane_isolation_failed_and_successful_late_read_link() {
    use std::os::unix::fs::symlink;

    // Part A: Failed late `read_link` in Lane 0 MUST NOT poison Lane 1's kind/attributes/StatKey.
    let f = Fixture::new();
    let target_b = f.root.join("target-b");
    std::fs::create_dir(&target_b).unwrap();
    file(&f.original.join("data.txt"), b"payload");
    symlink("data.txt", f.original.join("link")).unwrap();
    // Lane 0 is source-only (missing target), Lane 1 has paired `data.txt` and no `link` on target
    // (so initial observation does NOT demand `literal_link` for either lane).
    file(&target_b.join("data.txt"), b"payload");
    crate::test_support::set_time(&target_b.join("data.txt"), crate::test_support::timestamp());
    crate::test_support::set_time(
        &f.original.join("data.txt"),
        crate::test_support::timestamp(),
    );

    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(2));
    let fault = FaultAcquire::new(&resources);
    fault.fail_links.store(true, Ordering::Relaxed);

    let obs = observe_group_using(
        &AttrOnlyPolicy,
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::SOURCE_ONLY,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters),
        &fault,
    );
    assert!(obs.failed_lanes.is_empty());
    let mut group = obs.group;

    // Locate `link` slot index in Lane 0 and Lane 1.
    let link_idx_0 = group
        .lane(0)
        .unwrap()
        .entries()
        .find(|e| e.name == "link")
        .unwrap()
        .index;
    let link_idx_1 = group
        .lane(1)
        .unwrap()
        .entries()
        .find(|e| e.name == "link")
        .unwrap()
        .index;

    // Lane 0 performs late `read_link` enrichment and hits injected failure.
    let err = group
        .lane_mut(0)
        .unwrap()
        .enrich_donor_link_using(link_idx_0, &fault)
        .unwrap_err();
    assert!(err.to_string().contains("injected read_link failure"));

    // Verify Lane 0 sees `Failed("read_link")` for literal_link, yet its own `kind` and `attributes` stay Present!
    {
        let lane0 = group.lane(0).unwrap();
        let entry0 = lane0.entry(link_idx_0);
        let src0 = entry0.source.observed().unwrap().unwrap();
        assert_eq!(src0.kind, Available::Present(Kind::Symlink));
        assert!(src0.attributes.is_present());
        assert_eq!(src0.literal_link, Available::Failed("read_link"));
    }

    // Verify Lane 1 is COMPLETELY UNPOISONED: `kind`, `attributes`, `StatKey` on `data.txt`,
    // AND `literal_link == Available::NotRequested` on `link`!
    {
        let lane1 = group.lane(1).unwrap();
        let link1 = lane1.entry(link_idx_1);
        let src1 = link1.source.observed().unwrap().unwrap();
        assert_eq!(src1.kind, Available::Present(Kind::Symlink));
        assert!(src1.attributes.is_present());
        assert_eq!(src1.literal_link, Available::NotRequested);

        let data1 = lane1.entries().find(|e| e.name == "data.txt").unwrap();
        assert_eq!(data1.comparison, Comparison::Equal);
    }

    // Part B: Successful late `read_link` in Lane 0 MUST NOT leak into Lane 1's masked view.
    let counters2 = Arc::new(ObservationCounters::new(2));
    let ok_fault = FaultAcquire::new(&resources);
    let obs2 = observe_group_using(
        &AttrOnlyPolicy,
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::SOURCE_ONLY,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters2),
        &ok_fault,
    );
    let mut group2 = obs2.group;
    let idx0 = group2
        .lane(0)
        .unwrap()
        .entries()
        .find(|e| e.name == "link")
        .unwrap()
        .index;
    let idx1 = group2
        .lane(1)
        .unwrap()
        .entries()
        .find(|e| e.name == "link")
        .unwrap()
        .index;

    let target_text = group2.lane_mut(0).unwrap().enrich_donor_link(idx0).unwrap();
    assert_eq!(target_text, Path::new("data.txt"));
    assert_eq!(
        group2
            .lane(0)
            .unwrap()
            .entry(idx0)
            .source
            .observed()
            .unwrap()
            .unwrap()
            .literal_link,
        Available::Present(Path::new("data.txt"))
    );
    assert_eq!(
        group2
            .lane(1)
            .unwrap()
            .entry(idx1)
            .source
            .observed()
            .unwrap()
            .unwrap()
            .literal_link,
        Available::NotRequested,
        "Lane 0's successful late read_link must NEVER leak into Lane 1's masked view"
    );
    assert_eq!(counters2.snapshot().donor_link_acquisitions, 1);
}

#[test]
fn acquisition_cell_cross_lane_isolation_file_comparison_never_poisons_or_leaks_to_stat_key_peer() {
    /// Lane 0 requests heavy `exact_bytes` file comparison; Lane 1 requests light `stat_key` only.
    struct MixedRecipePolicy;
    impl ObservationPolicy for MixedRecipePolicy {
        type Context = ();
        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            let recipe = if input.lane == 0 {
                ComparisonRecipe::exact_bytes()
            } else {
                ComparisonRecipe::stat_key()
            };
            Ok(ShapeDecision::compare(
                recipe,
                SideDemands {
                    source: Demand {
                        attributes: true,
                        literal_link: false,
                        xattrs: None,
                    },
                    target: Demand {
                        attributes: true,
                        literal_link: false,
                        xattrs: None,
                    },
                },
            ))
        }
    }

    let f = Fixture::new();
    let target_b = f.root.join("target-b");
    std::fs::create_dir(&target_b).unwrap();
    // Same size and exact same mtime, DIFFERENT contents!
    file(&f.original.join("same_stat.bin"), b"aaaa");
    file(&f.target.join("same_stat.bin"), b"bbbb");
    file(&target_b.join("same_stat.bin"), b"bbbb");
    let ts = crate::test_support::timestamp();
    crate::test_support::set_time(&f.original.join("same_stat.bin"), ts);
    crate::test_support::set_time(&f.target.join("same_stat.bin"), ts);
    crate::test_support::set_time(&target_b.join("same_stat.bin"), ts);

    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(2));
    let fault = FaultAcquire::new(&resources);
    #[cfg(feature = "file-comparison")]
    fault.fail_open_regular.store(true, Ordering::Relaxed);

    let obs = observe_group_using(
        &MixedRecipePolicy,
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters),
        &fault,
    );
    assert!(obs.failed_lanes.is_empty());

    let lane0 = obs.group.lane(0).unwrap();
    let entry0 = lane0.entry(0);
    // Lane 0 hits Unresolved (when file-comparison enabled with injected fault) or Unsupported (when disabled).
    assert!(matches!(
        entry0.comparison,
        Comparison::Unresolved { .. } | Comparison::Unsupported { .. }
    ));
    assert!(entry0.terminal_comparison.is_present());

    // Lane 1 MUST stay completely unpoisoned: StatKey == Equal, terminal_comparison == NotRequested!
    let lane1 = obs.group.lane(1).unwrap();
    let entry1 = lane1.entry(0);
    assert_eq!(entry1.comparison, Comparison::Equal);
    assert_eq!(entry1.terminal_comparison, Available::NotRequested);
    assert!(entry1.paired_comparison.is_not_requested());
    assert!(
        entry1
            .source
            .observed()
            .unwrap()
            .unwrap()
            .attributes
            .is_present()
    );
    assert!(
        entry1
            .source
            .observed()
            .unwrap()
            .unwrap()
            .comparison
            .is_not_requested()
    );
}

#[test]
fn observation_counters_split_donor_paired_and_opaque_listings() {
    let f = Fixture::new();
    let target_b = f.root.join("target-b");
    std::fs::create_dir(&target_b).unwrap();
    std::fs::create_dir_all(f.original.join("paired")).unwrap();
    std::fs::create_dir_all(f.target.join("paired")).unwrap();
    std::fs::create_dir_all(f.original.join("opaque")).unwrap();
    std::fs::create_dir_all(f.original.join("mixed")).unwrap();
    std::fs::create_dir_all(f.target.join("mixed")).unwrap();
    std::fs::create_dir_all(f.target.join("target_only")).unwrap();
    file(&f.original.join("paired/a.txt"), b"hello");
    file(&f.target.join("paired/a.txt"), b"hello");
    file(&f.original.join("opaque/b.txt"), b"world");
    file(&f.original.join("mixed/c.txt"), b"mix");
    file(&f.target.join("mixed/c.txt"), b"mix");
    file(&f.target.join("target_only/d.txt"), b"only");

    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(2));
    let policy = ObserveAll::including_one_sided();

    // 1. Paired group: donor + target both active -> donor_paired_listings += 1.
    let obs_paired = observe_group(
        &policy,
        &f.original,
        Path::new("paired"),
        None,
        vec![GroupLaneRequest {
            lane: 0,
            sides: Sides::BOTH,
            context: (),
            target_root: &f.target,
            target_route: None,
        }],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters),
    );
    assert!(obs_paired.failed_lanes.is_empty());

    // 2. Opaque (source-only) group: all lanes source-only -> donor_opaque_listings += 1.
    let obs_opaque = observe_group(
        &policy,
        &f.original,
        Path::new("opaque"),
        None,
        vec![GroupLaneRequest {
            lane: 0,
            sides: Sides::SOURCE_ONLY,
            context: (),
            target_root: &f.target,
            target_route: None,
        }],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters),
    );
    assert!(obs_opaque.failed_lanes.is_empty());

    // 3. Mixed multi-lane group (lane 0 paired, lane 1 source-only) -> donor_paired_listings += 1.
    let obs_mixed = observe_group(
        &policy,
        &f.original,
        Path::new("mixed"),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::SOURCE_ONLY,
                context: (),
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters),
    );
    assert!(obs_mixed.failed_lanes.is_empty());

    // 4. Target-only group -> 0 donor listings.
    let obs_target_only = observe_group(
        &policy,
        &f.original,
        Path::new("target_only"),
        None,
        vec![GroupLaneRequest {
            lane: 0,
            sides: Sides::TARGET_ONLY,
            context: (),
            target_root: &f.target,
            target_route: None,
        }],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters),
    );
    assert!(obs_target_only.failed_lanes.is_empty());

    let snap = counters.snapshot();
    assert_eq!(snap.donor_paired_listings, 2);
    assert_eq!(snap.donor_opaque_listings, 1);
    assert_eq!(snap.donor_listings, 3);
    assert_eq!(
        snap.donor_paired_listings + snap.donor_opaque_listings,
        snap.donor_listings
    );
}

#[test]
fn recipe_identity_is_strict_and_configurable() {
    use crate::{ContentCheck, LayoutCheck, SampleBytes, StatChecks};

    assert!(SampleBytes::new(0).is_err());
    let r = ComparisonRecipe::content_hash()
        .with_stat(StatChecks::SIZE)
        .with_layout(LayoutCheck::SampledHash(SampleBytes::new(12345).unwrap()));
    assert_eq!(ComparisonRecipe::from_identity(&r.identity()).unwrap(), r);
    let mut id = r.identity();
    id.parameters[1] = 99;
    assert!(ComparisonRecipe::from_identity(&id).is_err());
    let mut id = r.identity();
    id.version += 1;
    assert!(ComparisonRecipe::from_identity(&id).is_err());
    assert_ne!(
        ComparisonRecipe::content_hash().identity(),
        ComparisonRecipe::content_hash()
            .with_content(ContentCheck::SampledHash(SampleBytes::KIB32))
            .identity()
    );
}

#[test]
fn terminal_evidence_is_recipe_bound_and_incomplete_evidence_is_not_equality() {
    use crate::{
        Comparator, ComparisonInput, ContentCheck, EntryFacts, FactOrigin, RecipeComparator,
        RecipeTerminal, SampleBytes, Shape, SideFacts, StatChecks,
    };

    let f = Fixture::new();
    f.both_file("entry", b"same");
    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(1));
    let stat = ComparisonRecipe::stat(StatChecks::SIZE);
    let policy = ObserveAll::paired_only().with_recipe(stat);
    let obs = observe_group(
        &policy,
        &f.original,
        Path::new(""),
        None,
        vec![GroupLaneRequest {
            lane: 0,
            sides: Sides::BOTH,
            context: (),
            target_root: &f.target,
            target_route: None,
        }],
        &DirectoryInput::Physical,
        Execution::Sequential,
        resources,
        counters,
    );
    assert!(obs.failed_lanes.is_empty());
    let lane = obs.group.lane(0).unwrap();
    let e = lane.entry(0);
    let sv_s = e.source.observed().unwrap().unwrap();
    let sv_t = e.target.unwrap();
    let base_facts = EntryFacts {
        terminal_comparison: e.terminal_comparison,
        paired_comparison: e.paired_comparison,
        source: Some(SideFacts {
            comparison: sv_s.comparison,
            early: sv_s.early.unwrap(),
            kind: Kind::File,
            origin: FactOrigin::AcquiredMetadata,
            attributes: sv_s.attributes,
            literal_link: sv_s.literal_link,
        }),
        target: Some(SideFacts {
            comparison: sv_t.comparison,
            early: sv_t.early.unwrap(),
            kind: Kind::File,
            origin: FactOrigin::AcquiredMetadata,
            attributes: sv_t.attributes,
            literal_link: sv_t.literal_link,
        }),
    };
    let shape = Shape {
        source: SourceObservation::Observed(Available::Present(Kind::File)),
        target: Some(Kind::File),
    };
    let recipe = ComparisonRecipe::content_hash();
    let make = |facts| ComparisonInput {
        shape,
        facts,
        source_path: sv_s.abs,
        target_path: sv_t.abs,
    };

    // No terminal or file evidence: the pure evaluator must not infer equality.
    assert!(
        RecipeComparator::new(recipe)
            .compare(make(base_facts))
            .is_err()
    );

    let terminal = RecipeTerminal::new(recipe, Comparison::Unsupported { code: 901 }).unwrap();
    let mut facts = base_facts;
    facts.terminal_comparison = Available::Present(&terminal);
    assert_eq!(
        RecipeComparator::new(recipe).compare(make(facts)).unwrap(),
        Comparison::Unsupported { code: 901 }
    );
    assert!(
        RecipeComparator::new(recipe.with_content(ContentCheck::SampledHash(SampleBytes::KIB32)))
            .compare(make(facts))
            .is_err()
    );
    assert!(RecipeComparator::new(stat).compare(make(facts)).is_err());

    let stat_terminal = RecipeTerminal::new(stat, Comparison::Unsupported { code: 901 }).unwrap();
    let mut stat_facts = facts;
    stat_facts.terminal_comparison = Available::Present(&stat_terminal);
    assert!(
        RecipeComparator::new(stat)
            .compare(make(stat_facts))
            .is_err()
    );

    assert!(RecipeTerminal::new(recipe, Comparison::Equal).is_none());
    assert!(RecipeTerminal::new(recipe, Comparison::Different).is_none());
    assert!(RecipeTerminal::new(recipe, Comparison::NotAssessed).is_none());

    let different = f.root.join("different");
    file(&different, b"different length");
    let metadata = std::fs::symlink_metadata(different).unwrap();
    facts.target.as_mut().unwrap().attributes = Available::Present(&metadata);
    assert!(RecipeComparator::new(recipe).compare(make(facts)).is_err());
}

#[cfg(not(feature = "file-comparison"))]
#[test]
fn disabled_backend_terminal_evidence_replays_all_recipes() {
    use crate::{
        Comparator, ComparisonInput, ContentCheck, EntryFacts, FactOrigin, LayoutCheck,
        RecipeComparator, Shape, SideFacts,
    };

    let f = Fixture::new();
    f.both_file("entry", b"same");
    let heavy_recipes = [
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash),
        ComparisonRecipe::exact_bytes(),
        ComparisonRecipe::layout_hash(),
        ComparisonRecipe::layout_hash().with_layout(LayoutCheck::FullHash),
        ComparisonRecipe::direct_layout(),
        ComparisonRecipe::layout_hash().with_content(ContentCheck::FullHash),
    ];
    for recipe in heavy_recipes {
        let resources = Arc::new(ObservationResources::default());
        let counters = Arc::new(ObservationCounters::new(1));
        let policy = ObserveAll::paired_only().with_recipe(recipe);
        let obs = observe_group(
            &policy,
            &f.original,
            Path::new(""),
            None,
            vec![GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            }],
            &DirectoryInput::Physical,
            Execution::Sequential,
            resources,
            counters,
        );
        assert!(obs.failed_lanes.is_empty(), "{recipe:?}");
        let lane = obs.group.lane(0).unwrap();
        let e = lane.entry(0);
        let expected = Comparison::Unsupported {
            code: observe::file::BACKEND_UNAVAILABLE,
        };
        assert_eq!(e.comparison, expected, "{recipe:?}");
        assert_eq!(
            e.terminal_comparison.present().unwrap().comparison(),
            expected
        );
        assert_eq!(e.terminal_comparison.present().unwrap().recipe(), recipe);
        assert!(
            e.source
                .observed()
                .unwrap()
                .unwrap()
                .comparison
                .is_not_requested()
        );

        // Verify pure RecipeComparator replay matches.
        let sv_s = e.source.observed().unwrap().unwrap();
        let sv_t = e.target.unwrap();
        let pure = RecipeComparator::new(recipe)
            .compare(ComparisonInput {
                shape: Shape {
                    source: SourceObservation::Observed(Available::Present(Kind::File)),
                    target: Some(Kind::File),
                },
                facts: EntryFacts {
                    terminal_comparison: e.terminal_comparison,
                    paired_comparison: e.paired_comparison,
                    source: Some(SideFacts {
                        comparison: sv_s.comparison,
                        early: sv_s.early.unwrap(),
                        kind: Kind::File,
                        origin: FactOrigin::AcquiredMetadata,
                        attributes: sv_s.attributes,
                        literal_link: sv_s.literal_link,
                    }),
                    target: Some(SideFacts {
                        comparison: sv_t.comparison,
                        early: sv_t.early.unwrap(),
                        kind: Kind::File,
                        origin: FactOrigin::AcquiredMetadata,
                        attributes: sv_t.attributes,
                        literal_link: sv_t.literal_link,
                    }),
                },
                source_path: sv_s.abs,
                target_path: sv_t.abs,
            })
            .unwrap();
        assert_eq!(pure, expected, "{recipe:?}");
    }
}

/// Wave 3a Witness: Per-admitting-target early admission builds 0 target cells and issues 0 target
/// stats for a lane that prunes `x`, even when a peer lane admits `x` in the same group (both
/// `Physical` and `TargetCensus`), and allocates 0 slots for entries pruned by all lanes.
#[test]
fn per_admitting_target_early_admission_skips_pruned_lane_cells_and_stats() {
    use std::collections::BTreeMap;

    struct LaneNameFilter;

    impl ObservationPolicy for LaneNameFilter {
        type Context = Vec<&'static str>;

        fn bind_root(
            &self,
            _root: RootBinding<'_>,
        ) -> Result<RootAdmission<Self::Context>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: Vec::new(),
                sides: Sides::BOTH,
            })
        }

        fn names(
            &self,
            allowed: &Self::Context,
            _parent: &Path,
            name: &OsStr,
            _presence: SidePresence,
            _early: EarlyHints,
        ) -> NameAdmission {
            if allowed.iter().any(|&a| OsStr::new(a) == name) {
                NameAdmission::Observe
            } else {
                NameAdmission::Prune
            }
        }

        fn shape(
            &self,
            _ctx: &Self::Context,
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<Self::Context>, PolicyError> {
            let src_present = matches!(
                input.source_kind,
                SourceObservation::Observed(Available::Present(_))
            );
            let tgt_present = matches!(input.target_kind, Available::Present(_));
            Ok(ShapeDecision::compare(
                ComparisonRecipe::stat_key(),
                SideDemands {
                    source: Demand {
                        attributes: src_present,
                        literal_link: false,
                        xattrs: None,
                    },
                    target: Demand {
                        attributes: tgt_present,
                        literal_link: false,
                        xattrs: None,
                    },
                },
            ))
        }
    }

    let f = Fixture::new();
    let target_b = f.root.join("target-b");
    std::fs::create_dir(&target_b).unwrap();

    // `x` exists on donor, target A, and target B.
    // `z0`..`z15` exist on all three and are pruned by BOTH lanes.
    file(&f.original.join("x"), b"hello-x");
    file(&f.target.join("x"), b"hello-x");
    file(&target_b.join("x"), b"hello-x-different");
    for i in 0..16 {
        let name = format!("z{i:02}");
        file(&f.original.join(&name), b"skip");
        file(&f.target.join(&name), b"skip");
        file(&target_b.join(&name), b"skip");
    }

    // 1. Physical k-way merge: Lane 0 admits ONLY `x`; Lane 1 prunes everything (including `x`).
    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(2));
    let obs = observe_group(
        &LaneNameFilter,
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: vec!["x"],
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: vec![],
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters),
    );
    assert!(obs.failed_lanes.is_empty());
    assert_eq!(
        obs.group.slot_count(),
        1,
        "all 16 universally pruned names must allocate 0 slots"
    );
    assert!(
        obs.group.slot_has_target_cell(0, 0),
        "admitting Lane 0 must have target cell for `x`"
    );
    assert!(
        !obs.group.slot_has_target_cell(0, 1),
        "pruning Lane 1 MUST build 0 target cell for `x` even though Lane 0 admitted `x`"
    );

    let l0 = obs.group.lane(0).unwrap();
    let l1 = obs.group.lane(1).unwrap();
    assert_eq!(l0.len(), 1);
    assert_eq!(l0.entry(0).name, OsStr::new("x"));
    assert_eq!(l0.entry(0).comparison, Comparison::Equal);
    assert_eq!(l0.pruned_names(), 16);
    assert!(l1.is_empty());
    assert_eq!(l1.pruned_names(), 17);

    let snap = counters.snapshot();
    assert_eq!(snap.donor_listings, 1);
    assert_eq!(
        snap.donor_metadata_acquisitions, 1,
        "only `x` stat'd on donor"
    );
    assert_eq!(
        snap.lanes[0].target_metadata_acquisitions, 1,
        "Lane 0 stat'd only `x`"
    );
    assert_eq!(
        snap.lanes[1].target_metadata_acquisitions, 0,
        "Lane 1 pruned `x` and all `z*`, so it MUST perform 0 target stats"
    );

    // 2. TargetCensus k-way merge: same guarantee with 0 donor listings and 0 donor stats.
    let counters_tc = Arc::new(ObservationCounters::new(2));
    let obs_tc = observe_group(
        &LaneNameFilter,
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::TARGET_ONLY,
                context: vec!["x"],
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::TARGET_ONLY,
                context: vec![],
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::TargetCensus,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters_tc),
    );
    assert!(obs_tc.failed_lanes.is_empty());
    assert_eq!(obs_tc.group.slot_count(), 1);
    assert!(obs_tc.group.slot_has_target_cell(0, 0));
    assert!(!obs_tc.group.slot_has_target_cell(0, 1));
    let snap_tc = counters_tc.snapshot();
    assert_eq!(snap_tc.donor_listings, 0);
    assert_eq!(snap_tc.donor_metadata_acquisitions, 0);
    assert_eq!(snap_tc.lanes[0].target_metadata_acquisitions, 1);
    assert_eq!(snap_tc.lanes[1].target_metadata_acquisitions, 0);

    // 3. Nearest-mapped-ancestor resolution for Focused, PhysicalShallow, PhysicalSubtree, and Exact override.
    use crate::observation::{DeclaredDirectory, DeclaredEntry, DeclaredRole, FocusedEntry};
    let mut manifest = BTreeMap::new();
    manifest.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![
            FocusedEntry::route_only("shallow", true, true),
            FocusedEntry::route_only("subtree", true, true),
            FocusedEntry::endpoint("leaf.txt", true, true),
        ]),
    );
    manifest.insert(PathBuf::from("shallow"), DeclaredDirectory::PhysicalShallow);
    manifest.insert(PathBuf::from("subtree"), DeclaredDirectory::PhysicalSubtree);
    manifest.insert(
        PathBuf::from("subtree/override"),
        DeclaredDirectory::Exact(vec![DeclaredEntry {
            name: "pinned".into(),
            source_requested: true,
            target_requested: true,
        }]),
    );
    let input = DirectoryInput::manifest(manifest);
    assert!(input.is_focused_directory(Path::new("")));
    assert!(!input.is_focused_directory(Path::new("shallow")));
    assert!(
        input.is_focused_directory(Path::new("shallow/child")),
        "PhysicalShallow must not inherit into unmentioned descendants"
    );
    assert!(!input.is_focused_directory(Path::new("subtree")));
    assert!(
        !input.is_focused_directory(Path::new("subtree/open/deep")),
        "PhysicalSubtree must inherit into unmentioned descendants"
    );
    assert!(
        input.is_focused_directory(Path::new("subtree/override")),
        "Explicit Exact override must narrow back to focused"
    );
    assert!(
        input.is_focused_directory(Path::new("subtree/override/deep")),
        "Explicit Exact override must reset PhysicalSubtree inheritance for its descendants"
    );

    // Verify `DeclaredRole` is exposed accurately on both `EntrySummary` and `EntryView` with 0 readdir.
    let counters_f = Arc::new(ObservationCounters::new(1));
    let obs_f = observe_group(
        &ObserveAll::including_one_sided(),
        &f.original,
        Path::new(""),
        None,
        vec![GroupLaneRequest {
            lane: 0,
            sides: Sides::BOTH,
            context: (),
            target_root: &f.target,
            target_route: None,
        }],
        &input,
        Execution::Sequential,
        resources,
        Arc::clone(&counters_f),
    );
    assert!(obs_f.failed_lanes.is_empty());
    assert!(obs_f.group.is_focused());
    let lane_f = obs_f.group.lane(0).unwrap();
    assert_eq!(lane_f.len(), 3);
    // Native byte sorted order: "leaf.txt", "shallow", "subtree"
    assert_eq!(lane_f.entry(0).name, OsStr::new("leaf.txt"));
    assert_eq!(lane_f.entry(0).declared_role, Some(DeclaredRole::Endpoint));
    assert_eq!(
        lane_f.entry_summary(0).declared_role,
        Some(DeclaredRole::Endpoint)
    );
    assert_eq!(lane_f.entry(1).name, OsStr::new("shallow"));
    assert_eq!(lane_f.entry(1).declared_role, Some(DeclaredRole::RouteOnly));
    assert_eq!(
        lane_f.entry_summary(1).declared_role,
        Some(DeclaredRole::RouteOnly)
    );
    assert_eq!(lane_f.entry(2).name, OsStr::new("subtree"));
    assert_eq!(lane_f.entry(2).declared_role, Some(DeclaredRole::RouteOnly));
    assert_eq!(
        lane_f.entry_summary(2).declared_role,
        Some(DeclaredRole::RouteOnly)
    );
    let snap_f = counters_f.snapshot();
    assert_eq!(
        snap_f.donor_listings, 0,
        "Focused directory must perform 0 donor readdirs"
    );
    assert_eq!(
        snap_f.target_listings, 0,
        "Focused directory must perform 0 target readdirs"
    );
}

#[test]
fn correspondences_dense_three_lane_participant_order_and_pruned_skip() {
    let f = Fixture::new();
    let t0 = f.root.join("p0");
    let t1 = f.root.join("p1");
    let t2 = f.root.join("p2");
    std::fs::create_dir_all(&t0).unwrap();
    std::fs::create_dir_all(&t1).unwrap();
    std::fs::create_dir_all(&t2).unwrap();

    // Shared across all 3: "alpha"
    // Present in p0 & p2 only: "beta"
    // Present in p1 only: "gamma"
    // Present in p2 only, and we will query &[1, 0] to verify unrequested lane rows are omitted!
    // Present in all 3, but pruned by names() on all lanes: "hidden"
    file(&t0.join("alpha"), b"a0");
    file(&t1.join("alpha"), b"a1");
    file(&t2.join("alpha"), b"a2");
    file(&t0.join("beta"), b"b0");
    file(&t2.join("beta"), b"b2");
    file(&t1.join("gamma"), b"g1");
    file(&t2.join("only_p2"), b"o2");
    file(&t0.join("hidden"), b"h0");
    file(&t1.join("hidden"), b"h1");
    file(&t2.join("hidden"), b"h2");

    struct HideHiddenPolicy;
    impl ObservationPolicy for HideHiddenPolicy {
        type Context = usize;
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<usize>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: root.lane,
                sides: Sides::TARGET_ONLY,
            })
        }
        fn names(
            &self,
            _lane: &usize,
            _parent: &Path,
            name: &OsStr,
            _p: SidePresence,
            _e: EarlyHints,
        ) -> NameAdmission {
            if name == "hidden" {
                NameAdmission::Prune
            } else {
                NameAdmission::Observe
            }
        }
        fn shape(
            &self,
            _lane: &usize,
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<usize>, PolicyError> {
            Ok(ShapeDecision::omit())
        }
    }

    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(3));
    let obs = observe_group(
        &HideHiddenPolicy,
        Path::new(""),
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::TARGET_ONLY,
                context: 0,
                target_root: &t0,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::TARGET_ONLY,
                context: 1,
                target_root: &t1,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 2,
                sides: Sides::TARGET_ONLY,
                context: 2,
                target_root: &t2,
                target_route: None,
            },
        ],
        &DirectoryInput::TargetCensus,
        Execution::Sequential,
        resources,
        counters,
    );
    assert!(obs.failed_lanes.is_empty());

    // 1. Non-ascending participant order &[2, 0, 1] + duplicate lane ID + non-participating lane 99:
    //    must yield native-sorted basenames and members in exact stable participant order [2, 0, 1].
    let mut scratch = crate::CorrespondenceScratch::new();
    let mut rows_out: Vec<(String, PathBuf, Vec<usize>)> = Vec::new();
    {
        let mut rows = obs
            .group
            .correspondences_with(&[2, 0, 2, 99, 1], &mut scratch);
        while let Some(row) = rows.next_row() {
            let lanes: Vec<usize> = row
                .members()
                .map(|(l, e)| {
                    assert_eq!(e.name, row.name());
                    assert_eq!(e.rel, row.relative());
                    l
                })
                .collect();
            assert!(!row.is_empty());
            assert_eq!(row.len(), lanes.len());
            rows_out.push((
                row.name().to_string_lossy().into_owned(),
                row.relative().to_path_buf(),
                lanes,
            ));
        }
    }
    assert_eq!(
        rows_out,
        vec![
            ("alpha".to_owned(), PathBuf::from("alpha"), vec![2, 0, 1]),
            ("beta".to_owned(), PathBuf::from("beta"), vec![2, 0]),
            ("gamma".to_owned(), PathBuf::from("gamma"), vec![1]),
            ("only_p2".to_owned(), PathBuf::from("only_p2"), vec![2]),
        ]
    );
    assert_eq!(scratch.emitted_members(), 7);
    assert!(scratch.slot_probes() > 0);

    // 2. Subset query &[1, 0]: row "only_p2" (exposed ONLY by lane 2) must be completely skipped!
    scratch.reset_stats();
    assert_eq!(scratch.slot_probes(), 0);
    assert_eq!(scratch.emitted_members(), 0);
    let mut sub_out: Vec<(String, Vec<usize>)> = Vec::new();
    {
        let mut rows = obs.group.correspondences_with(&[1, 0], &mut scratch);
        while let Some(row) = rows.next_row() {
            let lanes: Vec<usize> = row.members().map(|(l, _)| l).collect();
            sub_out.push((row.name().to_string_lossy().into_owned(), lanes));
        }
    }
    assert_eq!(
        sub_out,
        vec![
            ("alpha".to_owned(), vec![1, 0]),
            ("beta".to_owned(), vec![0]),
            ("gamma".to_owned(), vec![1]),
        ]
    );
    assert_eq!(scratch.emitted_members(), 4);

    // 3. Convenience `correspondences(&[0, 1, 2])` produces identical rows.
    let mut conv_out: Vec<(String, Vec<usize>)> = Vec::new();
    let mut conv = obs.group.correspondences(&[0, 1, 2]);
    while let Some(row) = conv.next_row() {
        conv_out.push((
            row.name().to_string_lossy().into_owned(),
            row.members().map(|(l, _)| l).collect(),
        ));
    }
    assert_eq!(
        conv_out,
        vec![
            ("alpha".to_owned(), vec![0, 1, 2]),
            ("beta".to_owned(), vec![0, 2]),
            ("gamma".to_owned(), vec![1]),
            ("only_p2".to_owned(), vec![2]),
        ]
    );
}

#[cfg(unix)]
#[test]
fn correspondences_preserves_per_lane_demand_masks() {
    let f = Fixture::new();
    let t0 = f.root.join("mask_a");
    let t1 = f.root.join("mask_b");
    std::fs::create_dir_all(&t0).unwrap();
    std::fs::create_dir_all(&t1).unwrap();
    std::os::unix::fs::symlink("target_a", t0.join("sym")).unwrap();
    std::os::unix::fs::symlink("target_b", t1.join("sym")).unwrap();

    struct AsymmetricMaskPolicy;
    impl ObservationPolicy for AsymmetricMaskPolicy {
        type Context = usize;
        fn bind_root(&self, root: RootBinding<'_>) -> Result<RootAdmission<usize>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: root.lane,
                sides: Sides::TARGET_ONLY,
            })
        }
        fn shape(
            &self,
            lane: &usize,
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<usize>, PolicyError> {
            let want_link = *lane == 0;
            Ok(ShapeDecision {
                assessment: crate::Assessment::Omit,
                demands: SideDemands {
                    source: Demand::NONE,
                    target: Demand {
                        attributes: want_link,
                        literal_link: want_link,
                        xattrs: None,
                    },
                },
                default_descent: None,
            })
        }
    }

    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(2));
    let obs = observe_group(
        &AsymmetricMaskPolicy,
        Path::new(""),
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::TARGET_ONLY,
                context: 0,
                target_root: &t0,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::TARGET_ONLY,
                context: 1,
                target_root: &t1,
                target_route: None,
            },
        ],
        &DirectoryInput::TargetCensus,
        Execution::Sequential,
        resources,
        counters,
    );
    assert!(obs.failed_lanes.is_empty());

    let mut scratch = crate::CorrespondenceScratch::new();
    let mut rows = obs.group.correspondences_with(&[0, 1], &mut scratch);
    let row = rows.next_row().expect("sym row");
    assert_eq!(row.name(), OsStr::new("sym"));
    let members: Vec<(usize, crate::EntryView<'_>)> = row.members().collect();
    assert_eq!(members.len(), 2);

    // Lane 0 demanded literal_link & attributes -> Present!
    let t0_view = members[0].1.target.expect("lane 0 target side");
    assert_eq!(
        t0_view.literal_link,
        Available::Present(Path::new("target_a"))
    );
    assert!(t0_view.attributes.is_present());

    // Lane 1 did NOT demand literal_link or attributes -> strictly NotRequested!
    let t1_view = members[1].1.target.expect("lane 1 target side");
    assert_eq!(t1_view.literal_link, Available::NotRequested);
    assert!(t1_view.attributes.is_not_requested());

    assert!(rows.next_row().is_none());
}

#[test]
fn correspondences_twenty_tree_identical_clustered_and_interleaved_probe_efficiency() {
    let f = Fixture::new();
    let resources = Arc::new(ObservationResources::default());

    struct CensusOmitPolicy;
    impl ObservationPolicy for CensusOmitPolicy {
        type Context = ();
        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::TARGET_ONLY,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            Ok(ShapeDecision::omit())
        }
    }

    const K: usize = 20;
    const FILES_PER_TREE: usize = 16;
    let participants: Vec<usize> = (0..K).collect();
    let mut scratch = crate::CorrespondenceScratch::new();

    // 1. 20 identical trees: ~1.00 slot probes per emitted member!
    let identical_roots: Vec<PathBuf> = (0..K)
        .map(|i| {
            let dir = f.root.join(format!("ident_{i:02}"));
            std::fs::create_dir_all(&dir).unwrap();
            for j in 0..FILES_PER_TREE {
                file(&dir.join(format!("shared_{j:02}")), b"x");
            }
            dir
        })
        .collect();
    let identical_obs = observe_group(
        &CensusOmitPolicy,
        Path::new(""),
        Path::new(""),
        None,
        identical_roots
            .iter()
            .enumerate()
            .map(|(lane, root)| GroupLaneRequest {
                lane,
                sides: Sides::TARGET_ONLY,
                context: (),
                target_root: root,
                target_route: None,
            })
            .collect(),
        &DirectoryInput::TargetCensus,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::new(ObservationCounters::new(K)),
    );
    let mut ident_rows = 0usize;
    {
        let mut rows = identical_obs
            .group
            .correspondences_with(&participants, &mut scratch);
        while let Some(row) = rows.next_row() {
            assert_eq!(row.len(), K);
            let lanes: Vec<usize> = row.members().map(|(l, _)| l).collect();
            assert_eq!(lanes, participants);
            ident_rows += 1;
        }
    }
    assert_eq!(ident_rows, FILES_PER_TREE);
    assert_eq!(scratch.emitted_members(), (K * FILES_PER_TREE) as u64);
    let ident_ratio = scratch.slot_probes() as f64 / scratch.emitted_members() as f64;
    assert!(
        ident_ratio <= 1.05,
        "20 identical trees must stay ~1.00 slot probes/member, got {ident_ratio:.2}"
    );

    // 2. 20 clustered disjoint trees (reusing the SAME scratch!): beats linear ~9.64 dramatically!
    scratch.reset_stats();
    let clustered_roots: Vec<PathBuf> = (0..K)
        .map(|i| {
            let dir = f.root.join(format!("clust_{i:02}"));
            std::fs::create_dir_all(&dir).unwrap();
            for j in 0..FILES_PER_TREE {
                file(&dir.join(format!("p{i:02}_f{j:02}")), b"x");
            }
            dir
        })
        .collect();
    let clustered_obs = observe_group(
        &CensusOmitPolicy,
        Path::new(""),
        Path::new(""),
        None,
        clustered_roots
            .iter()
            .enumerate()
            .map(|(lane, root)| GroupLaneRequest {
                lane,
                sides: Sides::TARGET_ONLY,
                context: (),
                target_root: root,
                target_route: None,
            })
            .collect(),
        &DirectoryInput::TargetCensus,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::new(ObservationCounters::new(K)),
    );
    let mut clust_rows = 0usize;
    let mut prev_name: Option<Vec<u8>> = None;
    {
        let mut rows = clustered_obs
            .group
            .correspondences_with(&participants, &mut scratch);
        while let Some(row) = rows.next_row() {
            let bytes = row.name().as_encoded_bytes().to_vec();
            if let Some(prev) = &prev_name {
                assert!(
                    prev.as_slice() < bytes.as_slice(),
                    "rows must stay strictly ascending"
                );
            }
            prev_name = Some(bytes);
            assert_eq!(row.len(), 1);
            clust_rows += 1;
        }
    }
    assert_eq!(clust_rows, K * FILES_PER_TREE);
    assert_eq!(scratch.emitted_members(), (K * FILES_PER_TREE) as u64);
    let clust_ratio = scratch.slot_probes() as f64 / scratch.emitted_members() as f64;
    assert!(
        clust_ratio <= 3.0,
        "20 clustered disjoint trees must stay well under log2(20), got {clust_ratio:.2}"
    );

    // 3. 20 adversarial interleaved disjoint trees (every adjacent filename comes from a different tree!):
    //    stays O(log2 K) (~5-6 probes/member vs ~19-20 linear!).
    scratch.reset_stats();
    let interleaved_roots: Vec<PathBuf> = (0..K)
        .map(|i| {
            let dir = f.root.join(format!("inter_{i:02}"));
            std::fs::create_dir_all(&dir).unwrap();
            for j in 0..FILES_PER_TREE {
                file(&dir.join(format!("f{j:02}_p{i:02}")), b"x");
            }
            dir
        })
        .collect();
    let interleaved_obs = observe_group(
        &CensusOmitPolicy,
        Path::new(""),
        Path::new(""),
        None,
        interleaved_roots
            .iter()
            .enumerate()
            .map(|(lane, root)| GroupLaneRequest {
                lane,
                sides: Sides::TARGET_ONLY,
                context: (),
                target_root: root,
                target_route: None,
            })
            .collect(),
        &DirectoryInput::TargetCensus,
        Execution::Sequential,
        resources,
        Arc::new(ObservationCounters::new(K)),
    );
    let mut inter_rows = 0usize;
    prev_name = None;
    {
        let mut rows = interleaved_obs
            .group
            .correspondences_with(&participants, &mut scratch);
        while let Some(row) = rows.next_row() {
            let bytes = row.name().as_encoded_bytes().to_vec();
            if let Some(prev) = &prev_name {
                assert!(
                    prev.as_slice() < bytes.as_slice(),
                    "interleaved rows must stay strictly ascending"
                );
            }
            prev_name = Some(bytes);
            assert_eq!(row.len(), 1);
            inter_rows += 1;
        }
    }
    assert_eq!(inter_rows, K * FILES_PER_TREE);
    assert_eq!(scratch.emitted_members(), (K * FILES_PER_TREE) as u64);
    let inter_ratio = scratch.slot_probes() as f64 / scratch.emitted_members() as f64;
    assert!(
        inter_ratio <= 6.5,
        "20 adversarial interleaved disjoint trees must stay ~log2(20), got {inter_ratio:.2}"
    );
}

#[test]
fn xattr_demand_union_and_equality_semantics() {
    use crate::{XattrNamespace, XattrObservation, XattrSet, xattrs_equal};

    assert_eq!(Demand::NONE.xattrs, None);
    assert_eq!(Demand::FULL.xattrs, None);

    let u = Demand::NONE.with_xattrs(XattrNamespace::UserOnly);
    let a = Demand::NONE.with_xattrs(XattrNamespace::All);
    assert_eq!(Demand::NONE.union(u).xattrs, Some(XattrNamespace::UserOnly));
    assert_eq!(u.union(Demand::NONE).xattrs, Some(XattrNamespace::UserOnly));
    assert_eq!(u.union(a).xattrs, Some(XattrNamespace::All));
    assert_eq!(a.union(u).xattrs, Some(XattrNamespace::All));

    let s1 = XattrObservation::Supported(XattrSet::new([(b"user.a".as_slice(), b"1".as_slice())]));
    let s2 = XattrObservation::Supported(XattrSet::new([(b"user.a".as_slice(), b"1".as_slice())]));
    let s3 = XattrObservation::Supported(XattrSet::new([(b"user.a".as_slice(), b"2".as_slice())]));
    assert_eq!(xattrs_equal(&s1, &s2), Some(true));
    assert_eq!(xattrs_equal(&s1, &s3), Some(false));
    assert_eq!(xattrs_equal(&s1, &XattrObservation::Unsupported), None);
    assert_eq!(xattrs_equal(&XattrObservation::Unsupported, &s1), None);
    assert_eq!(
        xattrs_equal(
            &XattrObservation::Unsupported,
            &XattrObservation::Unsupported
        ),
        None
    );
}

#[test]
fn acquisition_cell_xattr_cross_lane_isolation_upgrade_filter_and_zero_undemanded_calls() {
    use crate::{XattrNamespace, XattrObservation, XattrSet};

    struct SyntheticXattrAcquire<'a> {
        inner: Physical<'a>,
        xattr_calls: AtomicU64,
        fail_xattrs: AtomicBool,
    }

    impl<'a> SyntheticXattrAcquire<'a> {
        fn new(resources: &'a ObservationResources) -> Self {
            Self {
                inner: Physical::new(resources),
                xattr_calls: AtomicU64::new(0),
                fail_xattrs: AtomicBool::new(false),
            }
        }
    }

    impl Acquire for SyntheticXattrAcquire<'_> {
        fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error> {
            self.inner.list(path)
        }
        fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error> {
            self.inner.metadata(entry)
        }
        fn root_metadata(&self, path: &Path) -> Result<Metadata, Error> {
            self.inner.root_metadata(path)
        }
        fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
            self.inner.path_metadata(path)
        }
        fn link(&self, path: &Path) -> Result<PathBuf, Error> {
            self.inner.link(path)
        }
        fn xattrs(&self, path: &Path, ns: XattrNamespace) -> Result<XattrObservation, Error> {
            self.xattr_calls.fetch_add(1, Ordering::Relaxed);
            if self.fail_xattrs.load(Ordering::Relaxed) {
                return Err(Error::Io {
                    path: path.to_owned(),
                    operation: "list xattrs",
                    source: std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "injected xattr failure",
                    ),
                });
            }
            let full = XattrSet::new([
                (b"user.test".as_slice(), b"alpha".as_slice()),
                (b"security.label".as_slice(), b"sys".as_slice()),
            ]);
            Ok(XattrObservation::Supported(full.filter_namespace(ns)))
        }
    }

    struct PerLaneXattrPolicy {
        lane0: Option<XattrNamespace>,
        lane1: Option<XattrNamespace>,
    }

    impl ObservationPolicy for PerLaneXattrPolicy {
        type Context = ();
        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            let xattr_ns = if input.lane == 0 {
                self.lane0
            } else {
                self.lane1
            };
            let src_present = matches!(
                input.source_kind,
                SourceObservation::Observed(Available::Present(_))
            );
            let tgt_present = matches!(input.target_kind, Available::Present(_));
            Ok(ShapeDecision::compare(
                ComparisonRecipe::stat_key(),
                SideDemands {
                    source: Demand {
                        attributes: src_present,
                        literal_link: false,
                        xattrs: if src_present { xattr_ns } else { None },
                    },
                    target: Demand {
                        attributes: tgt_present,
                        literal_link: false,
                        xattrs: None,
                    },
                },
            ))
        }
    }

    let f = Fixture::new();
    let target_b = f.root.join("target-b");
    std::fs::create_dir(&target_b).unwrap();
    file(&f.original.join("item.txt"), b"payload");
    file(&f.target.join("item.txt"), b"payload");
    file(&target_b.join("item.txt"), b"payload");
    let ts = crate::test_support::timestamp();
    crate::test_support::set_time(&f.original.join("item.txt"), ts);
    crate::test_support::set_time(&f.target.join("item.txt"), ts);
    crate::test_support::set_time(&target_b.join("item.txt"), ts);

    let resources = Arc::new(ObservationResources::default());

    // 1. Default undemanded path: ZERO xattr calls!
    let counters_none = Arc::new(ObservationCounters::new(2));
    let acq_none = SyntheticXattrAcquire::new(&resources);
    let obs_none = observe_group_using(
        &PerLaneXattrPolicy {
            lane0: None,
            lane1: None,
        },
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters_none),
        &acq_none,
    );
    assert!(obs_none.failed_lanes.is_empty());
    assert_eq!(acq_none.xattr_calls.load(Ordering::Relaxed), 0);
    assert_eq!(counters_none.snapshot().donor_xattr_acquisitions, 0);
    assert_eq!(counters_none.snapshot().target_xattr_acquisitions, 0);
    assert_eq!(
        obs_none.group.lane(0).unwrap().entry(0).source_xattrs(),
        SourceObservation::Observed(Available::NotRequested)
    );
    assert_eq!(
        obs_none.group.lane(1).unwrap().entry(0).source_xattrs(),
        SourceObservation::Observed(Available::NotRequested)
    );

    // 2. Lane 0 demands UserOnly, Lane 1 demands None -> Lane 1 stays NotRequested (0 leakage)!
    let counters_iso = Arc::new(ObservationCounters::new(2));
    let acq_iso = SyntheticXattrAcquire::new(&resources);
    let obs_iso = observe_group_using(
        &PerLaneXattrPolicy {
            lane0: Some(XattrNamespace::UserOnly),
            lane1: None,
        },
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters_iso),
        &acq_iso,
    );
    assert!(obs_iso.failed_lanes.is_empty());
    assert_eq!(acq_iso.xattr_calls.load(Ordering::Relaxed), 1);
    assert_eq!(counters_iso.snapshot().donor_xattr_acquisitions, 1);

    let l0_x = obs_iso
        .group
        .lane(0)
        .unwrap()
        .entry(0)
        .source_xattrs()
        .observed()
        .unwrap()
        .present()
        .unwrap()
        .as_set()
        .unwrap();
    assert_eq!(l0_x.len(), 1);
    assert_eq!(l0_x.get(b"user.test"), Some(b"alpha".as_slice()));
    assert_eq!(l0_x.get(b"security.label"), None);
    assert_eq!(
        obs_iso.group.lane(1).unwrap().entry(0).source_xattrs(),
        SourceObservation::Observed(Available::NotRequested),
        "Lane 0's demanded xattrs must NEVER leak into Lane 1"
    );

    // 3. Upgrade UserOnly -> All via Lane 1 late enrichment: upgrades shared cell to All
    //    (2nd call), Lane 1 sees All, while Lane 0's existing view stays UserOnly!
    let mut group_iso = obs_iso.group;
    let upgraded = group_iso
        .lane_mut(1)
        .unwrap()
        .enrich_donor_xattrs_using(0, XattrNamespace::All, &acq_iso)
        .unwrap()
        .unwrap();
    assert_eq!(acq_iso.xattr_calls.load(Ordering::Relaxed), 2);
    assert_eq!(upgraded.as_set().unwrap().len(), 2);
    assert_eq!(
        upgraded.as_set().unwrap().get(b"security.label"),
        Some(b"sys".as_slice())
    );

    // Lane 0 still sees ONLY UserOnly!
    let l0_after = group_iso
        .lane(0)
        .unwrap()
        .entry(0)
        .source_xattrs()
        .observed()
        .unwrap()
        .present()
        .unwrap()
        .as_set()
        .unwrap();
    assert_eq!(l0_after.len(), 1);
    assert_eq!(l0_after.get(b"security.label"), None);

    // 4. Reverse direction: Lane 0 demands All first, Lane 1 demands UserOnly ->
    //    filtered down to UserOnly with ZERO extra xattr acquisitions!
    let counters_filter = Arc::new(ObservationCounters::new(2));
    let acq_filter = SyntheticXattrAcquire::new(&resources);
    let obs_filter = observe_group_using(
        &PerLaneXattrPolicy {
            lane0: Some(XattrNamespace::All),
            lane1: Some(XattrNamespace::UserOnly),
        },
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters_filter),
        &acq_filter,
    );
    assert!(obs_filter.failed_lanes.is_empty());
    assert_eq!(
        acq_filter.xattr_calls.load(Ordering::Relaxed),
        1,
        "Lane 1 demanding UserOnly after Lane 0 demanded All must reuse cached All with 0 extra syscalls"
    );
    let f0 = obs_filter
        .group
        .lane(0)
        .unwrap()
        .entry(0)
        .source_xattrs()
        .observed()
        .unwrap()
        .present()
        .unwrap()
        .as_set()
        .unwrap();
    let f1 = obs_filter
        .group
        .lane(1)
        .unwrap()
        .entry(0)
        .source_xattrs()
        .observed()
        .unwrap()
        .present()
        .unwrap()
        .as_set()
        .unwrap();
    assert_eq!(f0.len(), 2);
    assert_eq!(f1.len(), 1);
    assert_eq!(f1.get(b"user.test"), Some(b"alpha".as_slice()));
    assert_eq!(f1.get(b"security.label"), None);

    // 5. Failed late xattr enrichment on Lane 0 MUST NOT poison Lane 0's kind/attributes or Lane 1!
    let counters_err = Arc::new(ObservationCounters::new(2));
    let acq_err = SyntheticXattrAcquire::new(&resources);
    acq_err.fail_xattrs.store(true, Ordering::Relaxed);
    let obs_err = observe_group_using(
        &PerLaneXattrPolicy {
            lane0: None,
            lane1: None,
        },
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &target_b,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        Arc::clone(&counters_err),
        &acq_err,
    );
    let mut group_err = obs_err.group;
    let err = group_err
        .lane_mut(0)
        .unwrap()
        .enrich_donor_xattrs_using(0, XattrNamespace::UserOnly, &acq_err)
        .unwrap_err();
    assert!(err.to_string().contains("injected xattr failure"));

    let e0 = group_err.lane(0).unwrap().entry(0);
    let s0 = e0.source.observed().unwrap().unwrap();
    assert_eq!(s0.kind, Available::Present(Kind::File));
    assert!(s0.attributes.is_present());
    assert_eq!(s0.xattrs, Available::Failed("read_xattrs"));

    let e1 = group_err.lane(1).unwrap().entry(0);
    let s1 = e1.source.observed().unwrap().unwrap();
    assert_eq!(s1.kind, Available::Present(Kind::File));
    assert!(s1.attributes.is_present());
    assert_eq!(s1.xattrs, Available::NotRequested);
    assert_eq!(e1.comparison, Comparison::Equal);
}

#[test]
fn declared_exact_and_focused_reject_conflicting_duplicates_and_accept_identical_duplicates() {
    use crate::observation::{DeclaredDirectory, DeclaredEntry, DeclaredRole, FocusedEntry};
    use std::collections::BTreeMap;

    let f = Fixture::new();
    file(&f.target.join("a"), b"target-only-a");
    let resources = Arc::new(ObservationResources::default());

    let run = |input: &DirectoryInput| {
        let counters = Arc::new(ObservationCounters::new(2));
        observe_group(
            &ObserveAll::including_one_sided(),
            &f.original,
            Path::new(""),
            None,
            vec![
                GroupLaneRequest {
                    lane: 0,
                    sides: Sides::BOTH,
                    context: (),
                    target_root: &f.target,
                    target_route: None,
                },
                GroupLaneRequest {
                    lane: 1,
                    sides: Sides::BOTH,
                    context: (),
                    target_root: &f.target,
                    target_route: None,
                },
            ],
            input,
            Execution::Sequential,
            Arc::clone(&resources),
            counters,
        )
    };

    // 1. Focused conflicting duplicates in BOTH orders MUST fail all participating lanes with InvalidInput and admit 0 slots.
    for entries in [
        vec![
            FocusedEntry::route_only("a", true, true),
            FocusedEntry::endpoint("a", false, true),
        ],
        vec![
            FocusedEntry::endpoint("a", false, true),
            FocusedEntry::route_only("a", true, true),
        ],
        vec![
            FocusedEntry::route_only("a", true, true),
            FocusedEntry::endpoint("a", true, false),
        ],
        vec![
            FocusedEntry::endpoint("a", true, true),
            FocusedEntry::endpoint("a", false, true),
        ],
    ] {
        let mut manifest = BTreeMap::new();
        manifest.insert(PathBuf::new(), DeclaredDirectory::Focused(entries));
        let obs = run(&DirectoryInput::manifest(manifest));
        assert_eq!(
            obs.group.slot_count(),
            0,
            "conflicting Focused duplicate must admit 0 slots"
        );
        assert!(
            obs.group.is_empty(),
            "conflicting Focused duplicate must admit 0 healthy lanes"
        );
        assert_eq!(
            obs.failed_lanes.len(),
            2,
            "all participating lanes must fail cleanly"
        );
        for fl in &obs.failed_lanes {
            assert_eq!(fl.stage, "declared");
            match fl.error.as_ref() {
                Error::Io { source, .. } => {
                    assert_eq!(source.kind(), std::io::ErrorKind::InvalidInput);
                    assert!(
                        source
                            .to_string()
                            .contains("conflicting duplicate declared entry for basename"),
                        "unexpected message: {source}"
                    );
                }
                other => panic!("expected Error::Io(InvalidInput), got {other:?}"),
            }
        }
    }

    // 2. Focused identical duplicates succeed idempotently with 1 slot.
    {
        let mut manifest = BTreeMap::new();
        manifest.insert(
            PathBuf::new(),
            DeclaredDirectory::Focused(vec![
                FocusedEntry::endpoint("a", true, true),
                FocusedEntry::endpoint("a", true, true),
            ]),
        );
        let obs = run(&DirectoryInput::manifest(manifest));
        assert!(obs.failed_lanes.is_empty());
        assert_eq!(obs.group.slot_count(), 1);
        let lane0 = obs.group.lane(0).unwrap();
        assert_eq!(lane0.len(), 1);
        assert_eq!(lane0.entry(0).name, OsStr::new("a"));
        assert_eq!(lane0.entry(0).declared_role, Some(DeclaredRole::Endpoint));
    }

    // 3. Exact conflicting duplicates in BOTH orders fail all participating lanes with InvalidInput and admit 0 slots.
    for entries in [
        vec![
            DeclaredEntry {
                name: "a".into(),
                source_requested: true,
                target_requested: true,
            },
            DeclaredEntry {
                name: "a".into(),
                source_requested: false,
                target_requested: true,
            },
        ],
        vec![
            DeclaredEntry {
                name: "a".into(),
                source_requested: false,
                target_requested: true,
            },
            DeclaredEntry {
                name: "a".into(),
                source_requested: true,
                target_requested: true,
            },
        ],
    ] {
        let mut manifest = BTreeMap::new();
        manifest.insert(PathBuf::new(), DeclaredDirectory::Exact(entries));
        let obs = run(&DirectoryInput::manifest(manifest));
        assert_eq!(
            obs.group.slot_count(),
            0,
            "conflicting Exact duplicate must admit 0 slots"
        );
        assert!(obs.group.is_empty());
        assert_eq!(obs.failed_lanes.len(), 2);
        for fl in &obs.failed_lanes {
            match fl.error.as_ref() {
                Error::Io { source, .. } => {
                    assert_eq!(source.kind(), std::io::ErrorKind::InvalidInput);
                    assert!(
                        source
                            .to_string()
                            .contains("conflicting duplicate declared entry for basename")
                    );
                }
                other => panic!("expected Error::Io(InvalidInput), got {other:?}"),
            }
        }
    }

    // 4. Exact identical duplicates succeed idempotently with 1 slot.
    {
        let mut exact = BTreeMap::new();
        exact.insert(
            PathBuf::new(),
            vec![
                DeclaredEntry {
                    name: "a".into(),
                    source_requested: true,
                    target_requested: true,
                },
                DeclaredEntry {
                    name: "a".into(),
                    source_requested: true,
                    target_requested: true,
                },
            ],
        );
        let obs = run(&DirectoryInput::DeclaredExact(exact));
        assert!(obs.failed_lanes.is_empty());
        assert_eq!(obs.group.slot_count(), 1);
    }
}

#[test]
fn directory_input_allows_unrestricted_subtree_collapse_checks_ancestors_and_descendant_narrowings()
{
    use crate::observation::{DeclaredDirectory, FocusedEntry};
    use std::collections::BTreeMap;

    assert!(DirectoryInput::Physical.allows_unrestricted_subtree_collapse(Path::new("a")));
    assert!(!DirectoryInput::TargetCensus.allows_unrestricted_subtree_collapse(Path::new("a")));
    assert!(
        !DirectoryInput::DeclaredExact(BTreeMap::new())
            .allows_unrestricted_subtree_collapse(Path::new("a"))
    );

    // Root PhysicalSubtree without overrides -> allowed.
    let mut m_open = BTreeMap::new();
    m_open.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
    let open = DirectoryInput::manifest(m_open);
    assert!(open.allows_unrestricted_subtree_collapse(Path::new("a")));
    assert!(open.allows_unrestricted_subtree_collapse(Path::new("a/b")));

    // Root PhysicalSubtree + "a" narrowed to Focused -> refused.
    let mut m_focused = BTreeMap::new();
    m_focused.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
    m_focused.insert(
        PathBuf::from("a"),
        DeclaredDirectory::Focused(vec![FocusedEntry::route_only("hidden", true, true)]),
    );
    assert!(
        !DirectoryInput::manifest(m_focused).allows_unrestricted_subtree_collapse(Path::new("a"))
    );

    // Root PhysicalSubtree + "a" narrowed to Exact([]) -> refused.
    let mut m_exact = BTreeMap::new();
    m_exact.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
    m_exact.insert(PathBuf::from("a"), DeclaredDirectory::Exact(Vec::new()));
    assert!(
        !DirectoryInput::manifest(m_exact).allows_unrestricted_subtree_collapse(Path::new("a"))
    );

    // Root PhysicalSubtree + deeper "a/sub" narrowed to Exact([]) -> refused for "a", allowed for sibling "ab".
    let mut m_deep = BTreeMap::new();
    m_deep.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
    m_deep.insert(PathBuf::from("a/sub"), DeclaredDirectory::Exact(Vec::new()));
    let deep = DirectoryInput::manifest(m_deep);
    assert!(!deep.allows_unrestricted_subtree_collapse(Path::new("a")));
    assert!(deep.allows_unrestricted_subtree_collapse(Path::new("ab")));

    // Root PhysicalShallow -> never grants subtree authority.
    let mut m_shallow = BTreeMap::new();
    m_shallow.insert(PathBuf::new(), DeclaredDirectory::PhysicalShallow);
    assert!(
        !DirectoryInput::manifest(m_shallow).allows_unrestricted_subtree_collapse(Path::new("a"))
    );

    // Explicit "a" -> PhysicalSubtree below Focused root -> allowed unless narrowed below "a".
    let mut m_reopened = BTreeMap::new();
    m_reopened.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("a", true, true)]),
    );
    m_reopened.insert(PathBuf::from("a"), DeclaredDirectory::PhysicalSubtree);
    assert!(
        DirectoryInput::manifest(m_reopened.clone())
            .allows_unrestricted_subtree_collapse(Path::new("a"))
    );

    m_reopened.insert(PathBuf::from("a/sub"), DeclaredDirectory::PhysicalShallow);
    assert!(
        !DirectoryInput::manifest(m_reopened).allows_unrestricted_subtree_collapse(Path::new("a"))
    );
}

#[cfg(unix)]
#[test]
fn late_donor_enrichment_stays_lane_local_across_orders_warmth_and_inputs() {
    use crate::observation::{DeclaredDirectory, FocusedEntry, observe_peer_group};
    use observe::{XattrNamespace, XattrObservation, XattrSet};
    use std::collections::BTreeMap;
    use std::os::unix::fs::symlink;

    /// Counting wrapper over `Physical` that supplies `user.review=donor-tag` on donor paths
    /// and tracks exact link/metadata/xattr acquisition counts across lanes.
    struct DonorTagAcquire<'a> {
        inner: Physical<'a>,
        donor_root: PathBuf,
        donor_link_calls: AtomicU64,
        donor_meta_calls: AtomicU64,
        donor_xattr_calls: AtomicU64,
    }

    impl<'a> DonorTagAcquire<'a> {
        fn new(resources: &'a ObservationResources, donor_root: &Path) -> Self {
            Self {
                inner: Physical::new(resources),
                donor_root: donor_root.to_path_buf(),
                donor_link_calls: AtomicU64::new(0),
                donor_meta_calls: AtomicU64::new(0),
                donor_xattr_calls: AtomicU64::new(0),
            }
        }

        fn is_donor(&self, path: &Path) -> bool {
            path.starts_with(&self.donor_root)
        }
    }

    impl Acquire for DonorTagAcquire<'_> {
        fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error> {
            self.inner.list(path)
        }
        fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error> {
            if self.is_donor(&entry.path()) {
                self.donor_meta_calls.fetch_add(1, Ordering::Relaxed);
            }
            self.inner.metadata(entry)
        }
        fn root_metadata(&self, path: &Path) -> Result<Metadata, Error> {
            self.inner.root_metadata(path)
        }
        fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
            if self.is_donor(path) {
                self.donor_meta_calls.fetch_add(1, Ordering::Relaxed);
            }
            self.inner.path_metadata(path)
        }
        fn link(&self, path: &Path) -> Result<PathBuf, Error> {
            if self.is_donor(path) {
                self.donor_link_calls.fetch_add(1, Ordering::Relaxed);
            }
            self.inner.link(path)
        }
        fn xattrs(&self, path: &Path, ns: XattrNamespace) -> Result<XattrObservation, Error> {
            if self.is_donor(path) {
                self.donor_xattr_calls.fetch_add(1, Ordering::Relaxed);
                let set = XattrSet::new([(b"user.review".as_slice(), b"donor-tag".as_slice())]);
                return Ok(XattrObservation::Supported(set.filter_namespace(ns)));
            }
            Ok(XattrObservation::Supported(XattrSet::new(
                std::iter::empty::<(&[u8], &[u8])>(),
            )))
        }
    }

    fn assert_io_err_kind(err: &Error, expected: std::io::ErrorKind) {
        match err {
            Error::Io { source, .. } => {
                assert_eq!(source.kind(), expected, "unexpected io error kind: {err:?}")
            }
            other => panic!("expected Error::Io({expected:?}), got {other:?}"),
        }
    }

    // Replays the exact `recheck1` witness fixture plus an equal-length file `eq` (for
    // `probe_pair_sharing`) and a `sub/` directory (for `Focused` `RouteOnly`).
    let f = Fixture::new();
    let receiver_b = f.root.join("receiver-b");
    std::fs::create_dir(&receiver_b).unwrap();

    symlink("donor-link", f.original.join("link")).unwrap();
    file(&f.original.join("x"), b"some data"); // 9 bytes
    file(&f.original.join("eq"), b"same-size");
    std::fs::create_dir(f.original.join("sub")).unwrap();

    for rx in [&f.target, &receiver_b] {
        symlink("receiver-link", rx.join("link")).unwrap();
        file(&rx.join("x"), b"z"); // 1 byte
        file(&rx.join("eq"), b"same-size");
        std::fs::create_dir(rx.join("sub")).unwrap();
    }

    let resources = Arc::new(ObservationResources::default());

    let mut focused_map = BTreeMap::new();
    focused_map.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![
            FocusedEntry::endpoint("eq", true, true),
            FocusedEntry::endpoint("link", true, true),
            FocusedEntry::endpoint("sub", true, true),
            FocusedEntry::endpoint("x", true, true),
        ]),
    );
    let focused_with_route_only = {
        let mut m = BTreeMap::new();
        m.insert(
            PathBuf::new(),
            DeclaredDirectory::Focused(vec![
                FocusedEntry::endpoint("eq", true, true),
                FocusedEntry::endpoint("link", true, true),
                FocusedEntry::route_only("sub", true, true),
                FocusedEntry::endpoint("x", true, true),
            ]),
        );
        DirectoryInput::manifest(m)
    };
    let focused_input = DirectoryInput::manifest(focused_map);

    let inputs: &[(&str, &DirectoryInput)] = &[
        ("physical", &DirectoryInput::Physical),
        ("manifest-focused", &focused_input),
        ("manifest-focused-route-only", &focused_with_route_only),
    ];

    let find_idx = |group: &crate::observation::ObservedGroup<()>, lane_id: usize, name: &str| {
        group
            .lane(lane_id)
            .unwrap()
            .entries()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("lane {lane_id} missing entry {name}"))
            .index
    };

    let assert_target_only_lane_gets_absent =
        |group: &mut crate::observation::ObservedGroup<()>,
         lane_id: usize,
         acq: &DonorTagAcquire<'_>,
         label: &str| {
            let link_idx = find_idx(group, lane_id, "link");
            let x_idx = find_idx(group, lane_id, "x");
            let eq_idx = find_idx(group, lane_id, "eq");
            let sub_idx = find_idx(group, lane_id, "sub");

            for idx in [link_idx, x_idx, eq_idx, sub_idx] {
                assert_eq!(
                    group.lane(lane_id).unwrap().entry_summary(idx).source_kind,
                    SourceObservation::Observed(Available::Absent),
                    "{label}: TARGET_ONLY source_kind must be Observed(Absent)"
                );
                assert_eq!(
                    group.entry_demand(lane_id, idx).unwrap().source,
                    Demand::default(),
                    "{label}: TARGET_ONLY initial source demand must be empty"
                );
            }

            let link_before = acq.donor_link_calls.load(Ordering::Relaxed);
            let meta_before = acq.donor_meta_calls.load(Ordering::Relaxed);
            let xattr_before = acq.donor_xattr_calls.load(Ordering::Relaxed);

            {
                let mut lane = group.lane_mut(lane_id).unwrap();
                let link_err = lane.enrich_donor_link_using(link_idx, acq).unwrap_err();
                assert_io_err_kind(&link_err, std::io::ErrorKind::NotFound);

                let attrs = lane.enrich_donor_attributes_using(x_idx, acq).unwrap();
                assert!(
                    attrs.is_none(),
                    "{label}: TARGET_ONLY enrich_donor_attributes must be Ok(None)"
                );

                let xattrs = lane
                    .enrich_donor_xattrs_using(x_idx, XattrNamespace::UserOnly, acq)
                    .unwrap();
                assert!(
                    xattrs.is_none(),
                    "{label}: TARGET_ONLY enrich_donor_xattrs must be Ok(None)"
                );

                let sub_attrs = lane.enrich_donor_attributes_using(sub_idx, acq).unwrap();
                assert!(
                    sub_attrs.is_none(),
                    "{label}: TARGET_ONLY RouteOnly/dir attrs must be Ok(None)"
                );

                let sharing = lane.probe_pair_sharing(eq_idx).unwrap();
                assert!(
                    sharing.is_none(),
                    "{label}: TARGET_ONLY probe_pair_sharing must be Ok(None)"
                );
            }

            // ZERO donor acquisitions triggered and ZERO demand mutation on TARGET_ONLY lane.
            assert_eq!(
                acq.donor_link_calls.load(Ordering::Relaxed),
                link_before,
                "{label}: no donor link call"
            );
            assert_eq!(
                acq.donor_meta_calls.load(Ordering::Relaxed),
                meta_before,
                "{label}: no donor meta call"
            );
            assert_eq!(
                acq.donor_xattr_calls.load(Ordering::Relaxed),
                xattr_before,
                "{label}: no donor xattr call"
            );
            for idx in [link_idx, x_idx, eq_idx, sub_idx] {
                assert_eq!(
                    group.entry_demand(lane_id, idx).unwrap().source,
                    Demand::default(),
                    "{label}: TARGET_ONLY source demand must stay untouched after rejected enrichment"
                );
                assert!(
                    matches!(
                        group.lane(lane_id).unwrap().entry(idx).source,
                        SourceObservation::Observed(None)
                    ),
                    "{label}: TARGET_ONLY EntryView::source must remain Observed(None)"
                );
            }
        };

    let assert_paired_lane_gets_donor = |group: &mut crate::observation::ObservedGroup<()>,
                                         lane_id: usize,
                                         acq: &DonorTagAcquire<'_>,
                                         label: &str| {
        let link_idx = find_idx(group, lane_id, "link");
        let x_idx = find_idx(group, lane_id, "x");
        let eq_idx = find_idx(group, lane_id, "eq");

        let mut lane = group.lane_mut(lane_id).unwrap();
        let link_target = lane.enrich_donor_link_using(link_idx, acq).unwrap();
        assert_eq!(
            link_target,
            Path::new("donor-link"),
            "{label}: paired lane must read donor link"
        );

        let attrs = lane
            .enrich_donor_attributes_using(x_idx, acq)
            .unwrap()
            .unwrap();
        assert_eq!(
            attrs.len(),
            9,
            "{label}: paired lane must read 9-byte donor file"
        );

        let xattrs = lane
            .enrich_donor_xattrs_using(x_idx, XattrNamespace::UserOnly, acq)
            .unwrap()
            .unwrap();
        assert_eq!(
            xattrs.as_set().unwrap().get(b"user.review"),
            Some(b"donor-tag".as_slice()),
            "{label}: paired lane must read donor xattr"
        );

        let sharing = lane.probe_pair_sharing(eq_idx).unwrap();
        assert!(
            sharing.is_some(),
            "{label}: paired lane must probe pair sharing on equal-length file"
        );
    };

    for &(mode_name, input) in inputs {
        // 1. Lane 0 TARGET_ONLY alone.
        {
            let acq = DonorTagAcquire::new(&resources, &f.original);
            let counters = Arc::new(ObservationCounters::new(1));
            let mut obs = observe_group_using(
                &ObserveAll::including_one_sided(),
                &f.original,
                Path::new(""),
                None,
                vec![GroupLaneRequest {
                    lane: 0,
                    sides: Sides::TARGET_ONLY,
                    context: (),
                    target_root: &f.target,
                    target_route: None,
                }],
                input,
                Execution::Sequential,
                Arc::clone(&resources),
                Arc::clone(&counters),
                &acq,
            );
            assert!(obs.failed_lanes.is_empty(), "{mode_name} alone");
            assert_target_only_lane_gets_absent(
                &mut obs.group,
                0,
                &acq,
                &format!("{mode_name}/alone"),
            );
        }

        // 2. Lane 0 TARGET_ONLY + Lane 1 BOTH (cold donor cell first, then warm).
        for warm_first in [false, true] {
            let acq = DonorTagAcquire::new(&resources, &f.original);
            let counters = Arc::new(ObservationCounters::new(2));
            let mut obs = observe_group_using(
                &ObserveAll::including_one_sided(),
                &f.original,
                Path::new(""),
                None,
                vec![
                    GroupLaneRequest {
                        lane: 0,
                        sides: Sides::TARGET_ONLY,
                        context: (),
                        target_root: &f.target,
                        target_route: None,
                    },
                    GroupLaneRequest {
                        lane: 1,
                        sides: Sides::BOTH,
                        context: (),
                        target_root: &receiver_b,
                        target_route: None,
                    },
                ],
                input,
                Execution::Sequential,
                Arc::clone(&resources),
                Arc::clone(&counters),
                &acq,
            );
            assert!(
                obs.failed_lanes.is_empty(),
                "{mode_name} forward warm={warm_first}"
            );
            let label = format!("{mode_name}/forward/warm={warm_first}");
            if warm_first {
                assert_paired_lane_gets_donor(&mut obs.group, 1, &acq, &label);
                assert_target_only_lane_gets_absent(&mut obs.group, 0, &acq, &label);
            } else {
                assert_target_only_lane_gets_absent(&mut obs.group, 0, &acq, &label);
                assert_paired_lane_gets_donor(&mut obs.group, 1, &acq, &label);
            }
        }

        // 3. Reversed lane order: Lane 0 BOTH + Lane 1 TARGET_ONLY (cold and warm).
        for warm_first in [false, true] {
            let acq = DonorTagAcquire::new(&resources, &f.original);
            let counters = Arc::new(ObservationCounters::new(2));
            let mut obs = observe_group_using(
                &ObserveAll::including_one_sided(),
                &f.original,
                Path::new(""),
                None,
                vec![
                    GroupLaneRequest {
                        lane: 0,
                        sides: Sides::BOTH,
                        context: (),
                        target_root: &receiver_b,
                        target_route: None,
                    },
                    GroupLaneRequest {
                        lane: 1,
                        sides: Sides::TARGET_ONLY,
                        context: (),
                        target_root: &f.target,
                        target_route: None,
                    },
                ],
                input,
                Execution::Sequential,
                Arc::clone(&resources),
                Arc::clone(&counters),
                &acq,
            );
            assert!(
                obs.failed_lanes.is_empty(),
                "{mode_name} reversed warm={warm_first}"
            );
            let label = format!("{mode_name}/reversed/warm={warm_first}");
            if warm_first {
                assert_paired_lane_gets_donor(&mut obs.group, 0, &acq, &label);
                assert_target_only_lane_gets_absent(&mut obs.group, 1, &acq, &label);
            } else {
                assert_target_only_lane_gets_absent(&mut obs.group, 1, &acq, &label);
                assert_paired_lane_gets_donor(&mut obs.group, 0, &acq, &label);
            }
        }
    }

    // 4. Direct public `observe_group` replay of `recheck1` (alone vs paired, cold & warm).
    for (with_paired, warm_first) in [(false, false), (true, false), (true, true)] {
        let mut reqs = vec![GroupLaneRequest {
            lane: 0,
            sides: Sides::TARGET_ONLY,
            context: (),
            target_root: &f.target,
            target_route: None,
        }];
        if with_paired {
            reqs.push(GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &receiver_b,
                target_route: None,
            });
        }
        let counters = Arc::new(ObservationCounters::new(reqs.len()));
        let mut obs = observe_group(
            &ObserveAll::including_one_sided(),
            &f.original,
            Path::new(""),
            None,
            reqs,
            &DirectoryInput::Physical,
            Execution::Sequential,
            Arc::clone(&resources),
            Arc::clone(&counters),
        );
        assert!(obs.failed_lanes.is_empty());

        let l0_link = find_idx(&obs.group, 0, "link");
        let l0_x = find_idx(&obs.group, 0, "x");
        if with_paired && warm_first {
            let l1_link = find_idx(&obs.group, 1, "link");
            let l1_x = find_idx(&obs.group, 1, "x");
            let mut l1 = obs.group.lane_mut(1).unwrap();
            assert_eq!(
                l1.enrich_donor_link(l1_link).unwrap(),
                Path::new("donor-link")
            );
            assert_eq!(l1.enrich_donor_attributes(l1_x).unwrap().unwrap().len(), 9);
            assert!(
                l1.enrich_donor_xattrs(l1_x, XattrNamespace::UserOnly)
                    .unwrap()
                    .is_some()
            );
        }

        {
            let mut l0 = obs.group.lane_mut(0).unwrap();
            assert_io_err_kind(
                &l0.enrich_donor_link(l0_link).unwrap_err(),
                std::io::ErrorKind::NotFound,
            );
            assert!(l0.enrich_donor_attributes(l0_x).unwrap().is_none());
            assert!(
                l0.enrich_donor_xattrs(l0_x, XattrNamespace::UserOnly)
                    .unwrap()
                    .is_none()
            );
        }

        if with_paired && !warm_first {
            let l1_link = find_idx(&obs.group, 1, "link");
            let l1_x = find_idx(&obs.group, 1, "x");
            let mut l1 = obs.group.lane_mut(1).unwrap();
            assert_eq!(
                l1.enrich_donor_link(l1_link).unwrap(),
                Path::new("donor-link")
            );
            assert_eq!(l1.enrich_donor_attributes(l1_x).unwrap().unwrap().len(), 9);
            assert!(
                l1.enrich_donor_xattrs(l1_x, XattrNamespace::UserOnly)
                    .unwrap()
                    .is_some()
            );
        }
    }

    // 5. `observe_peer_group` classifies source as `NotRequested` across all lanes.
    {
        let counters = Arc::new(ObservationCounters::new(2));
        let mut obs = observe_peer_group(
            &ObserveAll::including_one_sided(),
            Path::new(""),
            vec![
                GroupLaneRequest {
                    lane: 0,
                    sides: Sides::TARGET_ONLY,
                    context: (),
                    target_root: &f.target,
                    target_route: None,
                },
                GroupLaneRequest {
                    lane: 1,
                    sides: Sides::TARGET_ONLY,
                    context: (),
                    target_root: &receiver_b,
                    target_route: None,
                },
            ],
            &DirectoryInput::Physical,
            Execution::Sequential,
            Arc::clone(&resources),
            Arc::clone(&counters),
        );
        assert!(obs.failed_lanes.is_empty());
        for lane_id in [0, 1] {
            let link_idx = find_idx(&obs.group, lane_id, "link");
            let x_idx = find_idx(&obs.group, lane_id, "x");
            let eq_idx = find_idx(&obs.group, lane_id, "eq");
            assert_eq!(
                obs.group
                    .lane(lane_id)
                    .unwrap()
                    .entry_summary(link_idx)
                    .source_kind,
                SourceObservation::NotRequested
            );
            let mut lane = obs.group.lane_mut(lane_id).unwrap();
            assert_io_err_kind(
                &lane.enrich_donor_link(link_idx).unwrap_err(),
                std::io::ErrorKind::InvalidInput,
            );
            assert_io_err_kind(
                &lane.enrich_donor_attributes(x_idx).unwrap_err(),
                std::io::ErrorKind::InvalidInput,
            );
            assert_io_err_kind(
                &lane
                    .enrich_donor_xattrs(x_idx, XattrNamespace::UserOnly)
                    .unwrap_err(),
                std::io::ErrorKind::InvalidInput,
            );
            assert!(lane.probe_pair_sharing(eq_idx).unwrap().is_none());
            assert_eq!(
                obs.group.entry_demand(lane_id, link_idx).unwrap().source,
                Demand::default()
            );
            assert_eq!(
                obs.group.entry_demand(lane_id, x_idx).unwrap().source,
                Demand::default()
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn late_enrichment_harmonizes_not_requested_and_preserves_paired_donor_sharing() {
    use crate::observation::{DeclaredDirectory, FocusedEntry};
    use observe::{XattrNamespace, XattrObservation, XattrSet};
    use std::collections::BTreeMap;
    use std::os::unix::fs::symlink;

    /// Policy that observes `Sides::BOTH` with zero initial demands so late enrichment
    /// performs and shares the single donor acquisition across two paired lanes.
    struct LazyBothPolicy;
    impl ObservationPolicy for LazyBothPolicy {
        type Context = ();
        fn bind_root(&self, _root: RootBinding<'_>) -> Result<RootAdmission<()>, PolicyError> {
            Ok(RootAdmission::Enter {
                context: (),
                sides: Sides::BOTH,
            })
        }
        fn shape(
            &self,
            _ctx: &(),
            _input: ShapeInput<'_>,
        ) -> Result<ShapeDecision<()>, PolicyError> {
            Ok(ShapeDecision::omit())
        }
    }

    struct CountingDonorAcquire<'a> {
        inner: Physical<'a>,
        donor_root: PathBuf,
        donor_link_calls: AtomicU64,
        donor_meta_calls: AtomicU64,
        donor_xattr_calls: AtomicU64,
    }

    impl<'a> CountingDonorAcquire<'a> {
        fn new(resources: &'a ObservationResources, donor_root: &Path) -> Self {
            Self {
                inner: Physical::new(resources),
                donor_root: donor_root.to_path_buf(),
                donor_link_calls: AtomicU64::new(0),
                donor_meta_calls: AtomicU64::new(0),
                donor_xattr_calls: AtomicU64::new(0),
            }
        }
    }

    impl Acquire for CountingDonorAcquire<'_> {
        fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error> {
            self.inner.list(path)
        }
        fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error> {
            if entry.path().starts_with(&self.donor_root) {
                self.donor_meta_calls.fetch_add(1, Ordering::Relaxed);
            }
            self.inner.metadata(entry)
        }
        fn root_metadata(&self, path: &Path) -> Result<Metadata, Error> {
            self.inner.root_metadata(path)
        }
        fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
            if path.starts_with(&self.donor_root) {
                self.donor_meta_calls.fetch_add(1, Ordering::Relaxed);
            }
            self.inner.path_metadata(path)
        }
        fn link(&self, path: &Path) -> Result<PathBuf, Error> {
            if path.starts_with(&self.donor_root) {
                self.donor_link_calls.fetch_add(1, Ordering::Relaxed);
            }
            self.inner.link(path)
        }
        fn xattrs(&self, path: &Path, ns: XattrNamespace) -> Result<XattrObservation, Error> {
            if path.starts_with(&self.donor_root) {
                self.donor_xattr_calls.fetch_add(1, Ordering::Relaxed);
                let set = XattrSet::new([(b"user.review".as_slice(), b"donor-tag".as_slice())]);
                return Ok(XattrObservation::Supported(set.filter_namespace(ns)));
            }
            Ok(XattrObservation::Supported(XattrSet::new(
                std::iter::empty::<(&[u8], &[u8])>(),
            )))
        }
    }

    fn assert_invalid_input(err: &Error) {
        match err {
            Error::Io { source, .. } => {
                assert_eq!(source.kind(), std::io::ErrorKind::InvalidInput, "{err:?}")
            }
            other => panic!("expected Error::Io(InvalidInput), got {other:?}"),
        }
    }

    let f = Fixture::new();
    let receiver_b = f.root.join("receiver-b");
    std::fs::create_dir(&receiver_b).unwrap();
    symlink("donor-link", f.original.join("link")).unwrap();
    file(&f.original.join("x"), b"some data");
    std::fs::create_dir(f.original.join("sub")).unwrap();
    for rx in [&f.target, &receiver_b] {
        symlink("receiver-link", rx.join("link")).unwrap();
        file(&rx.join("x"), b"z");
        std::fs::create_dir(rx.join("sub")).unwrap();
    }

    let resources = Arc::new(ObservationResources::default());

    // 1. Declared `Focused` with `source_requested: false` (including `RouteOnly`):
    //    ALL THREE `enrich_donor_*` uniformly return `Err(InvalidInput)` alone OR with paired lane,
    //    with 0 donor syscalls and untouched demand.
    let mut no_src_map = BTreeMap::new();
    no_src_map.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(vec![
            FocusedEntry::endpoint("link", false, true),
            FocusedEntry::route_only("sub", false, true),
            FocusedEntry::endpoint("x", false, true),
        ]),
    );
    let no_src_input = DirectoryInput::manifest(no_src_map);

    for with_paired in [false, true] {
        let acq = CountingDonorAcquire::new(&resources, &f.original);
        let mut reqs = vec![GroupLaneRequest {
            lane: 0,
            sides: Sides::TARGET_ONLY,
            context: (),
            target_root: &f.target,
            target_route: None,
        }];
        if with_paired {
            reqs.push(GroupLaneRequest {
                lane: 1,
                sides: Sides::BOTH,
                context: (),
                target_root: &receiver_b,
                target_route: None,
            });
        }
        let counters = Arc::new(ObservationCounters::new(reqs.len()));
        let mut obs = observe_group_using(
            &ObserveAll::including_one_sided(),
            &f.original,
            Path::new(""),
            None,
            reqs,
            &no_src_input,
            Execution::Sequential,
            Arc::clone(&resources),
            Arc::clone(&counters),
            &acq,
        );
        assert!(obs.failed_lanes.is_empty());

        let lane_ids: Vec<usize> = if with_paired { vec![0, 1] } else { vec![0] };
        for lane_id in lane_ids {
            for idx in 0..3 {
                assert_eq!(
                    obs.group
                        .lane(lane_id)
                        .unwrap()
                        .entry_summary(idx)
                        .source_kind,
                    SourceObservation::NotRequested
                );
                {
                    let mut lane = obs.group.lane_mut(lane_id).unwrap();
                    assert_invalid_input(&lane.enrich_donor_link_using(idx, &acq).unwrap_err());
                    assert_invalid_input(
                        &lane.enrich_donor_attributes_using(idx, &acq).unwrap_err(),
                    );
                    assert_invalid_input(
                        &lane
                            .enrich_donor_xattrs_using(idx, XattrNamespace::UserOnly, &acq)
                            .unwrap_err(),
                    );
                }
                assert_eq!(
                    obs.group.entry_demand(lane_id, idx).unwrap().source,
                    Demand::default()
                );
            }
        }
        assert_eq!(acq.donor_link_calls.load(Ordering::Relaxed), 0);
        assert_eq!(acq.donor_meta_calls.load(Ordering::Relaxed), 0);
        assert_eq!(acq.donor_xattr_calls.load(Ordering::Relaxed), 0);
    }

    // 2. Symmetry check: declared `target_requested: false` uniformly returns `Err(InvalidInput)`
    //    across all three `enrich_target_*` methods without mutating target demand.
    {
        let mut no_tgt_map = BTreeMap::new();
        no_tgt_map.insert(
            PathBuf::new(),
            DeclaredDirectory::Focused(vec![
                FocusedEntry::endpoint("link", true, false),
                FocusedEntry::endpoint("x", true, false),
            ]),
        );
        let counters = Arc::new(ObservationCounters::new(1));
        let mut obs = observe_group(
            &ObserveAll::including_one_sided(),
            &f.original,
            Path::new(""),
            None,
            vec![GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            }],
            &DirectoryInput::manifest(no_tgt_map),
            Execution::Sequential,
            Arc::clone(&resources),
            Arc::clone(&counters),
        );
        assert!(obs.failed_lanes.is_empty());
        for idx in 0..2 {
            assert_eq!(
                obs.group.lane(0).unwrap().entry_summary(idx).target_kind,
                Available::NotRequested
            );
            {
                let mut lane = obs.group.lane_mut(0).unwrap();
                assert_invalid_input(&lane.enrich_target_link(idx).unwrap_err());
                assert_invalid_input(&lane.enrich_target_attributes(idx).unwrap_err());
                assert_invalid_input(
                    &lane
                        .enrich_target_xattrs(idx, XattrNamespace::UserOnly)
                        .unwrap_err(),
                );
            }
            assert_eq!(
                obs.group.entry_demand(0, idx).unwrap().target,
                Demand::default()
            );
        }
    }

    // 3. Positive paired sharing control: TWO paired `Sides::BOTH` lanes STILL share the
    //    same donor `AcquisitionCell` (1 donor acquisition each for link, attributes, xattrs — NOT 2!)
    //    while keeping per-lane demand masks isolated until each lane enriches.
    {
        let acq = CountingDonorAcquire::new(&resources, &f.original);
        let counters = Arc::new(ObservationCounters::new(2));
        let mut obs = observe_group_using(
            &LazyBothPolicy,
            &f.original,
            Path::new(""),
            None,
            vec![
                GroupLaneRequest {
                    lane: 0,
                    sides: Sides::BOTH,
                    context: (),
                    target_root: &f.target,
                    target_route: None,
                },
                GroupLaneRequest {
                    lane: 1,
                    sides: Sides::BOTH,
                    context: (),
                    target_root: &receiver_b,
                    target_route: None,
                },
            ],
            &DirectoryInput::Physical,
            Execution::Sequential,
            Arc::clone(&resources),
            Arc::clone(&counters),
            &acq,
        );
        assert!(obs.failed_lanes.is_empty());

        let l0_link = obs
            .group
            .lane(0)
            .unwrap()
            .entries()
            .find(|e| e.name == "link")
            .unwrap()
            .index;
        let l0_x = obs
            .group
            .lane(0)
            .unwrap()
            .entries()
            .find(|e| e.name == "x")
            .unwrap()
            .index;
        let l1_link = obs
            .group
            .lane(1)
            .unwrap()
            .entries()
            .find(|e| e.name == "link")
            .unwrap()
            .index;
        let l1_x = obs
            .group
            .lane(1)
            .unwrap()
            .entries()
            .find(|e| e.name == "x")
            .unwrap()
            .index;

        let meta_before = acq.donor_meta_calls.load(Ordering::Relaxed);
        assert_eq!(acq.donor_link_calls.load(Ordering::Relaxed), 0);
        assert_eq!(acq.donor_xattr_calls.load(Ordering::Relaxed), 0);

        // Lane 0 enriches donor link, attributes, and xattrs.
        {
            let mut l0 = obs.group.lane_mut(0).unwrap();
            assert_eq!(
                l0.enrich_donor_link_using(l0_link, &acq).unwrap(),
                Path::new("donor-link")
            );
            assert_eq!(
                l0.enrich_donor_attributes_using(l0_x, &acq)
                    .unwrap()
                    .unwrap()
                    .len(),
                9
            );
            let x0 = l0
                .enrich_donor_xattrs_using(l0_x, XattrNamespace::UserOnly, &acq)
                .unwrap()
                .unwrap();
            assert_eq!(
                x0.as_set().unwrap().get(b"user.review"),
                Some(b"donor-tag".as_slice())
            );
        }
        let link_after_l0 = acq.donor_link_calls.load(Ordering::Relaxed);
        let meta_after_l0 = acq.donor_meta_calls.load(Ordering::Relaxed);
        let xattr_after_l0 = acq.donor_xattr_calls.load(Ordering::Relaxed);
        assert_eq!(link_after_l0, 1);
        assert!(meta_after_l0 <= meta_before + 1);
        assert_eq!(xattr_after_l0, 1);

        // Before Lane 1 enriches, Lane 1's demand mask stays isolated (`NotRequested`).
        assert_eq!(
            obs.group
                .lane(1)
                .unwrap()
                .entry(l1_link)
                .source
                .observed()
                .unwrap()
                .unwrap()
                .literal_link,
            Available::NotRequested
        );
        assert!(matches!(
            obs.group
                .lane(1)
                .unwrap()
                .entry(l1_x)
                .source
                .observed()
                .unwrap()
                .unwrap()
                .attributes,
            Available::NotRequested
        ));
        assert_eq!(
            obs.group
                .lane(1)
                .unwrap()
                .entry(l1_x)
                .source
                .observed()
                .unwrap()
                .unwrap()
                .xattrs,
            Available::NotRequested
        );

        // Lane 1 enriches the same donor facts -> reuses shared donor cells (ZERO extra calls!).
        {
            let mut l1 = obs.group.lane_mut(1).unwrap();
            assert_eq!(
                l1.enrich_donor_link_using(l1_link, &acq).unwrap(),
                Path::new("donor-link")
            );
            assert_eq!(
                l1.enrich_donor_attributes_using(l1_x, &acq)
                    .unwrap()
                    .unwrap()
                    .len(),
                9
            );
            let x1 = l1
                .enrich_donor_xattrs_using(l1_x, XattrNamespace::UserOnly, &acq)
                .unwrap()
                .unwrap();
            assert_eq!(
                x1.as_set().unwrap().get(b"user.review"),
                Some(b"donor-tag".as_slice())
            );
        }
        assert_eq!(
            acq.donor_link_calls.load(Ordering::Relaxed),
            link_after_l0,
            "paired lane 1 must reuse lane 0's donor link acquisition"
        );
        assert_eq!(
            acq.donor_meta_calls.load(Ordering::Relaxed),
            meta_after_l0,
            "paired lane 1 must reuse lane 0's donor metadata acquisition"
        );
        assert_eq!(
            acq.donor_xattr_calls.load(Ordering::Relaxed),
            xattr_after_l0,
            "paired lane 1 must reuse lane 0's donor xattr acquisition"
        );
    }
}

#[test]
fn directory_manifest_rejects_non_canonical_keys_and_conflicts() {
    use crate::observation::{DeclaredDirectory, DirectoryManifest};
    use std::collections::BTreeMap;

    // Canonical keys (including root "" and nested paths) succeed via all constructors.
    let mut valid = BTreeMap::new();
    valid.insert(PathBuf::new(), DeclaredDirectory::PhysicalSubtree);
    valid.insert(PathBuf::from("a"), DeclaredDirectory::PhysicalShallow);
    valid.insert(PathBuf::from("a/x/y"), DeclaredDirectory::Exact(Vec::new()));
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        valid.insert(
            PathBuf::from(OsStr::from_bytes(b"a/\xff")),
            DeclaredDirectory::Exact(Vec::new()),
        );
    }
    let manifest = DirectoryManifest::try_new(valid.clone()).expect("canonical keys must succeed");
    assert_eq!(manifest.len(), valid.len());
    assert_eq!(
        DirectoryManifest::try_from(valid.clone()).unwrap(),
        manifest
    );
    assert_eq!(
        DirectoryManifest::from_entries(valid.clone()).unwrap(),
        manifest
    );
    assert!(DirectoryInput::try_manifest(valid).is_ok());

    // Non-canonical and unsafe keys MUST be rejected so component-wise `BTreeMap::range`
    // can never miss a narrowing.
    let bad_keys: &[&str] = &[
        "a/./x", "./a", ".", "a/x/", "a//x", "..", "a/../x", "/", "/a",
    ];
    for &bad in bad_keys {
        let mut map = BTreeMap::new();
        map.insert(PathBuf::from(bad), DeclaredDirectory::Exact(Vec::new()));
        let err = DirectoryManifest::try_new(map).expect_err(&format!("must reject key {bad:?}"));
        assert_eq!(err.path(), Path::new(bad));
        let err2 = DirectoryManifest::from_entries([(
            PathBuf::from(bad),
            DeclaredDirectory::Exact(Vec::new()),
        )])
        .expect_err(&format!("from_entries must reject key {bad:?}"));
        assert_eq!(err2.path(), Path::new(bad));
    }

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let nul_key = PathBuf::from(OsStr::from_bytes(b"a\0b"));
        let mut map = BTreeMap::new();
        map.insert(nul_key.clone(), DeclaredDirectory::Exact(Vec::new()));
        let err = DirectoryManifest::try_new(map).expect_err("must reject NUL key");
        assert_eq!(err.path(), nul_key.as_path());
    }

    // Identical duplicate in `from_entries` succeeds idempotently; conflicting duplicate fails.
    let dup_ok = DirectoryManifest::from_entries([
        (PathBuf::from("a"), DeclaredDirectory::PhysicalSubtree),
        (PathBuf::from("a"), DeclaredDirectory::PhysicalSubtree),
    ])
    .expect("identical duplicate must succeed");
    assert_eq!(dup_ok.len(), 1);

    let dup_err = DirectoryManifest::from_entries([
        (PathBuf::from("a"), DeclaredDirectory::PhysicalSubtree),
        (PathBuf::from("a"), DeclaredDirectory::Exact(Vec::new())),
    ])
    .expect_err("conflicting duplicate must fail");
    assert_eq!(dup_err.path(), Path::new("a"));

    // Standalone collapse queries with non-normal paths (`./a`, `..`, `a/../b`, `/a`)
    // MUST refuse collapse even when root is `PhysicalSubtree` so a narrowing at `"a"`
    // cannot be bypassed via unnormalized query spelling.
    let open = DirectoryInput::manifest(BTreeMap::from([
        (PathBuf::new(), DeclaredDirectory::PhysicalSubtree),
        (PathBuf::from("a"), DeclaredDirectory::Exact(Vec::new())),
    ]));
    for unsafe_q in ["./a", ".", "..", "a/../b", "/a"] {
        assert!(
            !open.allows_unrestricted_subtree_collapse(Path::new(unsafe_q)),
            "standalone collapse query must refuse non-normal path {unsafe_q:?}"
        );
    }
}

#[test]
fn manifest_range_predicates_match_reference_oracle_exhaustively() {
    use crate::observation::{
        DeclaredDirectory, DeclaredEntry, DeclaredRole, DirectoryManifest, FocusedEntry,
        manifest_allows_collapse_with_parent, manifest_has_requested_descendants_with_parent,
    };
    use std::collections::BTreeMap;

    // Simple brute-force reference oracles matching the original 9344c7a3 semantics.
    fn ref_allows_collapse(map: &BTreeMap<PathBuf, DeclaredDirectory>, dir_rel: &Path) -> bool {
        let mut has_subtree_authority = false;
        let mut cursor: Option<&Path> = Some(dir_rel);
        while let Some(cur) = cursor {
            if let Some(dir) = map.get(cur) {
                has_subtree_authority = matches!(dir, DeclaredDirectory::PhysicalSubtree);
                break;
            }
            cursor = cur.parent();
        }
        if !has_subtree_authority {
            return false;
        }
        !map.iter().any(|(k, v)| {
            (k == dir_rel || k.starts_with(dir_rel))
                && !matches!(v, DeclaredDirectory::PhysicalSubtree)
        })
    }

    fn ref_has_requested_descendants(
        map: &BTreeMap<PathBuf, DeclaredDirectory>,
        dir_rel: &Path,
    ) -> bool {
        let mut exact_at_self = false;
        for (k, dir) in map {
            if k == dir_rel {
                exact_at_self = true;
            }
            if k == dir_rel || k.starts_with(dir_rel) {
                let non_empty = match dir {
                    DeclaredDirectory::Exact(v) => !v.is_empty(),
                    DeclaredDirectory::Focused(v) => !v.is_empty(),
                    DeclaredDirectory::PhysicalShallow
                    | DeclaredDirectory::PhysicalSubtree
                    | DeclaredDirectory::TargetCensus => true,
                };
                if non_empty {
                    return true;
                }
            }
        }
        if exact_at_self {
            return false;
        }
        let mut ancestor = dir_rel.parent();
        while let Some(anc) = ancestor {
            if let Some(dir) = map.get(anc) {
                return matches!(dir, DeclaredDirectory::PhysicalSubtree);
            }
            ancestor = anc.parent();
        }
        false
    }

    fn ref_parent_inherits(map: &BTreeMap<PathBuf, DeclaredDirectory>, dir_rel: &Path) -> bool {
        let mut ancestor = dir_rel.parent();
        while let Some(anc) = ancestor {
            if let Some(dir) = map.get(anc) {
                return matches!(dir, DeclaredDirectory::PhysicalSubtree);
            }
            ancestor = anc.parent();
        }
        false
    }

    let states: [Option<DeclaredDirectory>; 8] = [
        None,
        Some(DeclaredDirectory::Exact(Vec::new())),
        Some(DeclaredDirectory::Exact(vec![DeclaredEntry {
            name: "f".into(),
            source_requested: true,
            target_requested: true,
        }])),
        Some(DeclaredDirectory::Focused(Vec::new())),
        Some(DeclaredDirectory::Focused(vec![FocusedEntry::endpoint(
            "f", true, true,
        )])),
        Some(DeclaredDirectory::PhysicalShallow),
        Some(DeclaredDirectory::PhysicalSubtree),
        Some(DeclaredDirectory::TargetCensus),
    ];

    let keys: [PathBuf; 6] = [
        PathBuf::new(),
        PathBuf::from("a"),
        PathBuf::from("a/x"),
        PathBuf::from("a/x/y"),
        PathBuf::from("a-"),
        PathBuf::from("ab"),
    ];

    #[cfg(unix)]
    let non_utf8_child: PathBuf = {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(OsStr::from_bytes(b"a/\xff"))
    };
    #[cfg(not(unix))]
    let non_utf8_child: PathBuf = PathBuf::from("a/z");

    let queries: [PathBuf; 10] = [
        PathBuf::new(),
        PathBuf::from("a"),
        PathBuf::from("a/x"),
        PathBuf::from("a/x/y"),
        PathBuf::from("a-"),
        PathBuf::from("ab"),
        PathBuf::from("a/./x"),
        PathBuf::from("a/x/y/unmapped"),
        PathBuf::from("a/unmapped"),
        non_utf8_child.clone(),
    ];

    // Exhaustively enumerate all 8^6 = 262,144 combinations (alternating an extra
    // non-UTF-8 child narrowing on odd indices), matching 2,621,440 answer pairs!
    let mut map: BTreeMap<PathBuf, DeclaredDirectory> = BTreeMap::new();
    let mut checked_pairs: u64 = 0;

    for code in 0u32..(8u32.pow(6)) {
        map.clear();
        let mut n = code;
        for key in &keys {
            let s = (n & 7) as usize;
            n >>= 3;
            if let Some(dir) = &states[s] {
                map.insert(key.clone(), dir.clone());
            }
        }
        if code & 1 == 1 {
            let extra = if code & 2 == 0 {
                DeclaredDirectory::Exact(Vec::new())
            } else {
                DeclaredDirectory::PhysicalSubtree
            };
            map.insert(non_utf8_child.clone(), extra);
        }

        for q in &queries {
            let parent_inherits = ref_parent_inherits(&map, q);
            let got_collapse = manifest_allows_collapse_with_parent(&map, q, || parent_inherits);
            let exp_collapse = ref_allows_collapse(&map, q);
            assert_eq!(
                got_collapse, exp_collapse,
                "collapse mismatch at code={code} q={q:?} map={map:?}"
            );

            let got_requested =
                manifest_has_requested_descendants_with_parent(&map, q, || parent_inherits);
            let exp_requested = ref_has_requested_descendants(&map, q);
            assert_eq!(
                got_requested, exp_requested,
                "requested mismatch at code={code} q={q:?} map={map:?}"
            );
            checked_pairs += 1;
        }
    }
    assert_eq!(checked_pairs, 2_621_440);

    // Also verify `DirectoryInput::DeclaredExact` range-limited `has_requested_descendants`
    // against a brute-force reference oracle.
    let exact_states: [Option<Vec<DeclaredEntry>>; 3] = [
        None,
        Some(Vec::new()),
        Some(vec![DeclaredEntry {
            name: "e".into(),
            source_requested: true,
            target_requested: true,
        }]),
    ];
    for code in 0u32..(3u32.pow(6)) {
        let mut exact_map: BTreeMap<PathBuf, Vec<DeclaredEntry>> = BTreeMap::new();
        let mut n = code;
        for key in &keys {
            let s = (n % 3) as usize;
            n /= 3;
            if let Some(entries) = &exact_states[s] {
                exact_map.insert(key.clone(), entries.clone());
            }
        }
        let input = DirectoryInput::DeclaredExact(exact_map.clone());
        for q in &queries {
            let exp = exact_map
                .iter()
                .any(|(k, entries)| (k == q || k.starts_with(q)) && !entries.is_empty());
            assert_eq!(
                input.has_requested_descendants(q),
                exp,
                "DeclaredExact requested mismatch at code={code} q={q:?}"
            );
        }
    }

    // Verify live `ObservedGroup` / `ObservedLane` / `RebasedLane` lazy predicates match
    // the reference oracle, including detached after dropping `DirectoryInput` and rebased views.
    let f = Fixture::new();
    std::fs::create_dir_all(f.original.join("a/x")).unwrap();
    std::fs::create_dir_all(f.original.join("ab")).unwrap();
    std::fs::create_dir_all(f.target.join("a/x")).unwrap();
    std::fs::create_dir_all(f.target.join("ab")).unwrap();
    let resources = Arc::new(ObservationResources::default());

    let live_cases: Vec<(&str, PathBuf, BTreeMap<PathBuf, DeclaredDirectory>)> = vec![
        (
            "root_subtree_with_empty_override_above_deeper_request",
            PathBuf::new(),
            BTreeMap::from([
                (PathBuf::new(), DeclaredDirectory::PhysicalSubtree),
                (PathBuf::from("a"), DeclaredDirectory::Exact(Vec::new())),
                (
                    PathBuf::from("a/x"),
                    DeclaredDirectory::Exact(vec![DeclaredEntry {
                        name: "leaf".into(),
                        source_requested: true,
                        target_requested: true,
                    }]),
                ),
            ]),
        ),
        (
            "root_focused_route_only_with_empty_override_above_deeper_request",
            PathBuf::new(),
            BTreeMap::from([
                (
                    PathBuf::new(),
                    DeclaredDirectory::Focused(vec![
                        FocusedEntry::route_only("a", true, true),
                        FocusedEntry::endpoint("ab", true, true),
                    ]),
                ),
                (PathBuf::from("a"), DeclaredDirectory::Exact(Vec::new())),
                (
                    PathBuf::from("a/x"),
                    DeclaredDirectory::Exact(vec![DeclaredEntry {
                        name: "leaf".into(),
                        source_requested: true,
                        target_requested: true,
                    }]),
                ),
                (PathBuf::from("ab"), DeclaredDirectory::PhysicalSubtree),
            ]),
        ),
        (
            "root_shallow_never_inherits_collapse",
            PathBuf::new(),
            BTreeMap::from([
                (PathBuf::new(), DeclaredDirectory::PhysicalShallow),
                (PathBuf::from("ab"), DeclaredDirectory::PhysicalSubtree),
            ]),
        ),
        (
            "nested_dir_under_root_subtree_with_narrowed_child",
            PathBuf::from("a"),
            BTreeMap::from([
                (PathBuf::new(), DeclaredDirectory::PhysicalSubtree),
                (PathBuf::from("a/x"), DeclaredDirectory::PhysicalShallow),
            ]),
        ),
    ];

    for (label, rel, map) in live_cases {
        let obs = {
            let input = DirectoryInput::Manifest(DirectoryManifest::try_new(map.clone()).unwrap());
            let counters = Arc::new(ObservationCounters::new(1));
            observe_group(
                &ObserveAll::including_one_sided(),
                &f.original,
                &rel,
                None,
                vec![GroupLaneRequest {
                    lane: 0,
                    sides: Sides::BOTH,
                    context: (),
                    target_root: &f.target,
                    target_route: None,
                }],
                &input,
                Execution::Sequential,
                Arc::clone(&resources),
                counters,
            )
            // `input` drops here: `obs.group` must answer lazily from its bound handle!
        };
        assert!(obs.failed_lanes.is_empty(), "{label}");
        let lane = obs.group.lane(0).unwrap();
        let rebased = lane.rebased(7, Path::new("display-prefix"));
        let rebased_view = rebased.as_observed();
        assert!(!lane.is_empty(), "{label}");
        for idx in 0..lane.len() {
            let entry = lane.entry(idx);
            let exp_collapse = ref_allows_collapse(&map, entry.rel);
            let exp_requested = entry.declared_role == Some(DeclaredRole::RouteOnly)
                && ref_has_requested_descendants(&map, entry.rel);
            assert_eq!(
                lane.slot_allows_unrestricted_subtree_collapse(idx),
                exp_collapse,
                "{label} slot={:?} collapse",
                entry.rel
            );
            assert_eq!(
                lane.slot_has_requested_descendants(idx),
                exp_requested,
                "{label} slot={:?} requested",
                entry.rel
            );
            // Rebased lane MUST resolve against original `slot.rel`, never the display prefix!
            assert_eq!(
                rebased_view.slot_allows_unrestricted_subtree_collapse(idx),
                exp_collapse,
                "{label} rebased slot={:?} collapse",
                entry.rel
            );
            assert_eq!(
                rebased_view.slot_has_requested_descendants(idx),
                exp_requested,
                "{label} rebased slot={:?} requested",
                entry.rel
            );
        }
    }
}

#[test]
fn manifest_observation_does_zero_eager_queries_and_lazy_queries_are_bounded() {
    use crate::observation::{DeclaredDirectory, FocusedEntry, manifest_query_metrics};
    use std::collections::BTreeMap;

    // Part A: `recheck0` witness — 2,048 paired equal files under `payload/` with
    // 0, 128, 512, and 2,048 unrelated overrides under `other/rNNNN` (before `payload/`)
    // and `zzz/rNNNN` (after `payload/`, forcing the single outside-stop row).
    let f = Fixture::new();
    let payload_s = f.original.join("payload");
    let payload_t = f.target.join("payload");
    std::fs::create_dir(&payload_s).unwrap();
    std::fs::create_dir(&payload_t).unwrap();
    for i in 0..2048 {
        let name = format!("f{i:04}");
        file(&payload_s.join(&name), b"");
        file(&payload_t.join(&name), b"");
    }
    let resources = Arc::new(ObservationResources::default());

    for unrelated in [0usize, 128, 512, 2048] {
        for (prefix, expected_query_visits) in [("other", 0u64), ("zzz", u64::from(unrelated > 0))]
        {
            let mut map = BTreeMap::from([(PathBuf::new(), DeclaredDirectory::PhysicalSubtree)]);
            for i in 0..unrelated {
                map.insert(
                    PathBuf::from(format!("{prefix}/r{i:04}")),
                    DeclaredDirectory::Exact(Vec::new()),
                );
            }
            let input = DirectoryInput::manifest(map);
            let counters = Arc::new(ObservationCounters::new(1));

            manifest_query_metrics::reset();
            let result = observe_group(
                &ObserveAll::including_one_sided(),
                &f.original,
                Path::new("payload"),
                None,
                vec![GroupLaneRequest {
                    lane: 0,
                    sides: Sides::BOTH,
                    context: (),
                    target_root: &f.target,
                    target_route: None,
                }],
                &input,
                Execution::Sequential,
                Arc::clone(&resources),
                counters,
            );
            assert!(result.failed_lanes.is_empty());
            assert_eq!(result.group.lane(0).unwrap().len(), 2048);
            assert_eq!(
                manifest_query_metrics::collapse_row_visits(),
                0,
                "observation must do 0 eager collapse row visits (prefix={prefix}, unrelated={unrelated})"
            );
            assert_eq!(
                manifest_query_metrics::requested_row_visits(),
                0,
                "observation must do 0 eager requested-descendant row visits (prefix={prefix}, unrelated={unrelated})"
            );

            // Drop input to prove the detached `ObservedGroup` keeps answering accurately.
            drop(input);

            let lane = result.group.lane(0).unwrap();
            assert_eq!(lane.entry(0).rel, Path::new("payload/f0000"));
            manifest_query_metrics::reset();
            assert!(lane.slot_allows_unrestricted_subtree_collapse(0));
            let visits = manifest_query_metrics::collapse_row_visits();
            assert_eq!(
                visits, expected_query_visits,
                "single lazy collapse query must visit <= 1 outside-stop row (prefix={prefix}, unrelated={unrelated})"
            );
            assert!(visits <= 1);
        }
    }

    // Part B: `R` sorted `RouteOnly` children cost O(R log M) (1 row visit per route),
    // NOT O(R^2) = R(R+3)/2.
    let f_routes = Fixture::new();
    const ROUTE_COUNT: usize = 512;
    let mut root_entries = Vec::with_capacity(ROUTE_COUNT);
    let mut populated_map = BTreeMap::new();
    let mut empty_map = BTreeMap::new();
    for i in 0..ROUTE_COUNT {
        let name = format!("r{i:04}");
        std::fs::create_dir(f_routes.original.join(&name)).unwrap();
        std::fs::create_dir(f_routes.target.join(&name)).unwrap();
        root_entries.push(FocusedEntry::route_only(&name, true, true));
        populated_map.insert(
            PathBuf::from(&name),
            DeclaredDirectory::Focused(vec![FocusedEntry::endpoint("leaf", true, true)]),
        );
    }
    populated_map.insert(
        PathBuf::new(),
        DeclaredDirectory::Focused(root_entries.clone()),
    );
    empty_map.insert(PathBuf::new(), DeclaredDirectory::Focused(root_entries));
    for i in 0..ROUTE_COUNT {
        empty_map.insert(
            PathBuf::from(format!("zzz/u{i:04}")),
            DeclaredDirectory::Exact(Vec::new()),
        );
    }

    // Populated routes: 0 visits during observation, exact 1 visit per queried route (512 vs 131,840).
    {
        let input = DirectoryInput::manifest(populated_map);
        let counters = Arc::new(ObservationCounters::new(1));
        manifest_query_metrics::reset();
        let obs = observe_group(
            &ObserveAll::including_one_sided(),
            &f_routes.original,
            Path::new(""),
            None,
            vec![GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f_routes.target,
                target_route: None,
            }],
            &input,
            Execution::Sequential,
            Arc::clone(&resources),
            counters,
        );
        assert!(obs.failed_lanes.is_empty());
        assert_eq!(manifest_query_metrics::collapse_row_visits(), 0);
        assert_eq!(manifest_query_metrics::requested_row_visits(), 0);

        let lane = obs.group.lane(0).unwrap();
        assert_eq!(lane.len(), ROUTE_COUNT);
        manifest_query_metrics::reset();
        for i in 0..ROUTE_COUNT {
            assert!(lane.slot_has_requested_descendants(i));
        }
        assert_eq!(
            manifest_query_metrics::requested_row_visits(),
            ROUTE_COUNT as u64,
            "querying all R populated RouteOnly children must visit 1 row per route (O(R log M)), not O(R^2)"
        );
    }

    // Empty/unmapped routes with 512 unrelated trailing rows: 0 visits during observation,
    // <= 1 outside-stop row per queried route.
    {
        let input = DirectoryInput::manifest(empty_map);
        let counters = Arc::new(ObservationCounters::new(1));
        manifest_query_metrics::reset();
        let obs = observe_group(
            &ObserveAll::including_one_sided(),
            &f_routes.original,
            Path::new(""),
            None,
            vec![GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f_routes.target,
                target_route: None,
            }],
            &input,
            Execution::Sequential,
            Arc::clone(&resources),
            counters,
        );
        assert!(obs.failed_lanes.is_empty());
        assert_eq!(manifest_query_metrics::collapse_row_visits(), 0);
        assert_eq!(manifest_query_metrics::requested_row_visits(), 0);

        let lane = obs.group.lane(0).unwrap();
        assert_eq!(lane.len(), ROUTE_COUNT);
        manifest_query_metrics::reset();
        for i in 0..ROUTE_COUNT {
            assert!(!lane.slot_has_requested_descendants(i));
        }
        assert_eq!(
            manifest_query_metrics::requested_row_visits(),
            ROUTE_COUNT as u64,
            "querying all R empty RouteOnly children must visit <= 1 outside-stop row per route"
        );
    }
}

#[cfg(unix)]
#[test]
fn enrichable_lane_classify_pair_inode_relation_is_length_independent_and_zero_fiemap() {
    use crate::InodeRelation;
    use std::os::unix::fs::symlink;

    let f = Fixture::new();
    let outside = f.root.join("outside_alias");
    file(&f.original.join("unequal_linked"), &[b'd'; 64]);
    file(&f.target.join("unequal_linked"), &[b'r'; 63]);
    std::fs::hard_link(f.target.join("unequal_linked"), &outside).unwrap();

    file(&f.original.join("same_inode"), &[b's'; 32]);
    std::fs::hard_link(f.original.join("same_inode"), f.target.join("same_inode")).unwrap();

    file(&f.original.join("private_unequal"), &[b'a'; 10]);
    file(&f.target.join("private_unequal"), &[b'b'; 20]);

    symlink("same_inode", f.original.join("sym")).unwrap();
    symlink("same_inode", f.target.join("sym")).unwrap();

    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(2));
    let mut obs = observe_group(
        &ObserveAll::including_one_sided(),
        &f.original,
        Path::new(""),
        None,
        vec![
            GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
            GroupLaneRequest {
                lane: 1,
                sides: Sides::TARGET_ONLY,
                context: (),
                target_root: &f.target,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        counters,
    );
    assert!(obs.failed_lanes.is_empty());

    let find = |group: &crate::ObservedGroup<()>, lane_id: usize, name: &str| {
        let lane = group.lane(lane_id).unwrap();
        (0..lane.len())
            .find(|&i| lane.entry(i).name == name)
            .unwrap()
    };

    let idx_linked = find(&obs.group, 0, "unequal_linked");
    let idx_same = find(&obs.group, 0, "same_inode");
    let idx_priv = find(&obs.group, 0, "private_unequal");
    let idx_sym = find(&obs.group, 0, "sym");
    let idx_to = find(&obs.group, 1, "unequal_linked");

    {
        let mut lane0 = obs.group.lane_mut(0).unwrap();
        assert_eq!(
            lane0.classify_pair_inode_relation(idx_linked).unwrap(),
            Some(InodeRelation::DistinctMultiplyLinkedInode)
        );
        assert_eq!(
            lane0.classify_pair_inode_relation(idx_same).unwrap(),
            Some(InodeRelation::SameInode)
        );
        assert_eq!(
            lane0.classify_pair_inode_relation(idx_priv).unwrap(),
            Some(InodeRelation::DistinctPrivateInode)
        );
        assert_eq!(lane0.classify_pair_inode_relation(idx_sym).unwrap(), None);
    }
    {
        let mut lane1 = obs.group.lane_mut(1).unwrap();
        assert_eq!(
            lane1.classify_pair_inode_relation(idx_to).unwrap(),
            None,
            "TARGET_ONLY lane must not observe donor inode relation"
        );
    }
    assert_eq!(
        obs.group.donor_sharing_stats(),
        crate::DonorSharingCacheStats::default()
    );
    assert!(
        obs.group.take_donor_sharing().is_empty(),
        "classify_pair_inode_relation must perform zero FIEMAP probes"
    );
}
