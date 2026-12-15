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
    Available, DirectoryInput, EarlyHints, GroupLaneRequest, NameAdmission, ObservationCounters, ObservationPolicy, ObserveAll, PolicyError, RootAdmission,
    RootBinding, ShapeDecision, ShapeInput, SidePresence, Sides, SourceObservation, observe_group, observe_group_using,
};
use crate::test_support::{Fixture, file};
use crate::{Comparison, ComparisonRecipe, Demand, Error, Execution, Kind, ObservationResources, SideDemands};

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
    fn open_regular(&self, path: &Path, expected: &Metadata) -> Result<observe::file::Observed<observe::file::RegularFile>, Error> {
        if self.fail_open_regular.load(Ordering::Relaxed) {
            return Ok(observe::file::Observed::Unresolved(observe::file::OBSERVED_CHANGE));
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
                source: std::io::Error::new(std::io::ErrorKind::PermissionDenied, "injected read_link failure"),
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

    fn names(&self, _ctx: &(), _parent: &Path, _name: &OsStr, _presence: SidePresence, _early: EarlyHints) -> NameAdmission {
        NameAdmission::Observe
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let src_present = matches!(input.source_kind, SourceObservation::Observed(Available::Present(_)));
        let tgt_present = matches!(input.target_kind, Available::Present(_));
        Ok(ShapeDecision::compare(
            ComparisonRecipe::stat_key(),
            SideDemands {
                source: Demand {
                    attributes: src_present,
                    literal_link: false,
                },
                target: Demand {
                    attributes: tgt_present,
                    literal_link: false,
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
    crate::test_support::set_time(&f.original.join("data.txt"), crate::test_support::timestamp());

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
    let err = group.lane_mut(0).unwrap().enrich_donor_link_using(link_idx_0, &fault).unwrap_err();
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
    let idx0 = group2.lane(0).unwrap().entries().find(|e| e.name == "link").unwrap().index;
    let idx1 = group2.lane(1).unwrap().entries().find(|e| e.name == "link").unwrap().index;

    let target_text = group2.lane_mut(0).unwrap().enrich_donor_link(idx0).unwrap();
    assert_eq!(target_text, Path::new("data.txt"));
    assert_eq!(
        group2.lane(0).unwrap().entry(idx0).source.observed().unwrap().unwrap().literal_link,
        Available::Present(Path::new("data.txt"))
    );
    assert_eq!(
        group2.lane(1).unwrap().entry(idx1).source.observed().unwrap().unwrap().literal_link,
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
        fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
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
                    },
                    target: Demand {
                        attributes: true,
                        literal_link: false,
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
    assert!(entry1.source.observed().unwrap().unwrap().attributes.is_present());
    assert!(entry1.source.observed().unwrap().unwrap().comparison.is_not_requested());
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
    use crate::{Comparator, ComparisonInput, ContentCheck, EntryFacts, FactOrigin, RecipeComparator, RecipeTerminal, SampleBytes, Shape, SideFacts, StatChecks};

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
    assert!(RecipeComparator::new(recipe).compare(make(base_facts)).is_err());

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
    assert!(RecipeComparator::new(stat).compare(make(stat_facts)).is_err());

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
    use crate::{Comparator, ComparisonInput, ContentCheck, EntryFacts, FactOrigin, LayoutCheck, RecipeComparator, Shape, SideFacts};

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
        assert_eq!(e.terminal_comparison.present().unwrap().comparison(), expected);
        assert_eq!(e.terminal_comparison.present().unwrap().recipe(), recipe);
        assert!(e.source.observed().unwrap().unwrap().comparison.is_not_requested());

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
