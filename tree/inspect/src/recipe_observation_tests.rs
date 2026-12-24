//! File-comparison recipe invariants recovered onto `observe_group` and `ObservationPolicy`.
//!
//! Ported from historical `2e2ec856~1:tree/inspect/src/recipe_tests.rs` by behavioral invariant
//! rather than removed `0.12` `Policy` names.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use diff_dirs_tree_observe as observe;
use diff_dirs_tree_observe::file::{
    ADDRESS_DOMAIN, OBSERVATION_LIMIT, OBSERVED_CHANGE, Observed, RegularFile, UNSUPPORTED_MAPPING,
};
use diff_dirs_tree_observe::layout::{LayoutBinding, LayoutDomain, LayoutPage, RawExtent};

use crate::acquire::{Acquire, Physical};
use crate::observation::{
    Available, DeclaredEntry, DirectoryInput, EarlyHints, EntryView, GroupLaneRequest,
    GroupObservation, NameAdmission, ObservationCounters, ObservationPolicy, ObservedLane,
    ObservedRecipe, PolicyError, RootAdmission, RootBinding, ShapeDecision, ShapeInput,
    SidePresence, SideView, Sides, SourceObservation, observe_group_using,
};
use crate::test_support::{Fixture, file, set_time, timestamp};
use crate::{
    Comparator, Comparison, ComparisonInput, ComparisonRecipe, ContentCheck, Demand, EntryFacts,
    Error, Execution, FactOrigin, Kind, LayoutCheck, ObservationResources, RecipeComparator,
    SampleBytes, Shape, SideDemands, SideFacts, StatChecks,
};

type RecipeSelector = Box<dyn Fn(usize, &OsStr) -> Option<ComparisonRecipe> + Send + Sync>;
type NameFilter = Box<dyn Fn(usize, &OsStr) -> bool + Send + Sync>;

/// Observation policy driving per-lane and/or per-entry `ComparisonRecipe` selection.
struct RecipePolicy {
    /// Per-lane recipe selector; receives `(lane, name)`. Returning `None` selects `Assessment::Omit`.
    select: RecipeSelector,
    /// Optional pre-stat name filter; returning `false` returns `NameAdmission::Prune`.
    admit: NameFilter,
}

impl RecipePolicy {
    fn fixed(recipe: ComparisonRecipe) -> Self {
        Self {
            select: Box::new(move |_, _| Some(recipe)),
            admit: Box::new(|_, _| true),
        }
    }

    fn omitted() -> Self {
        Self {
            select: Box::new(|_, _| None),
            admit: Box::new(|_, _| true),
        }
    }

    fn pruned() -> Self {
        Self {
            select: Box::new(|_, _| Some(ComparisonRecipe::content_hash())),
            admit: Box::new(|_, _| false),
        }
    }

    fn by_lane(recipes: Vec<ComparisonRecipe>) -> Self {
        Self {
            select: Box::new(move |lane, _| Some(recipes[lane])),
            admit: Box::new(|_, _| true),
        }
    }

    fn by_entry(
        f: impl Fn(usize, &OsStr) -> Option<ComparisonRecipe> + Send + Sync + 'static,
    ) -> Self {
        Self {
            select: Box::new(f),
            admit: Box::new(|_, _| true),
        }
    }
}

impl ObservationPolicy for RecipePolicy {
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
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        if (self.admit)(0, name) {
            NameAdmission::Observe
        } else {
            NameAdmission::Prune
        }
    }

    fn shape(&self, _ctx: &(), input: ShapeInput<'_>) -> Result<ShapeDecision<()>, PolicyError> {
        let Some(recipe) = (self.select)(input.lane, input.name) else {
            return Ok(ShapeDecision::omit());
        };
        let src_present = matches!(
            input.source_kind,
            SourceObservation::Observed(Available::Present(_))
        );
        let tgt_present = matches!(input.target_kind, Available::Present(_));
        let demands = SideDemands {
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
        };
        Ok(ShapeDecision::compare(recipe, demands))
    }
}

fn heavy_recipes() -> [ComparisonRecipe; 7] {
    [
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash),
        ComparisonRecipe::exact_bytes(),
        ComparisonRecipe::layout_hash(),
        ComparisonRecipe::layout_hash().with_layout(LayoutCheck::FullHash),
        ComparisonRecipe::direct_layout(),
        ComparisonRecipe::layout_hash().with_content(ContentCheck::FullHash),
    ]
}

fn entry_facts_from_view<'a>(e: &EntryView<'a>) -> EntryFacts<'a> {
    let to_side = |sv: SideView<'a>| SideFacts {
        comparison: sv.comparison,
        early: sv.early.expect("observed side carries early hints"),
        kind: sv.kind.present().expect("observed side has present kind"),
        origin: FactOrigin::AcquiredMetadata,
        attributes: sv.attributes,
        literal_link: sv.literal_link,
    };
    EntryFacts {
        terminal_comparison: e.terminal_comparison,
        paired_comparison: e.paired_comparison,
        source: e.source.observed().flatten().map(to_side),
        target: e.target.map(to_side),
    }
}

/// Verifies pure `RecipeComparator::compare` replay parity for every compatible leaf in `lane`.
fn assert_lane_recipe_parity(
    lane: &ObservedLane<'_, ()>,
    recipe_for: impl Fn(&OsStr) -> Option<ComparisonRecipe>,
) {
    for e in lane.entries() {
        let Some(recipe) =
            recipe_for(e.name).filter(|_| !e.omitted && e.comparison != Comparison::NotAssessed)
        else {
            continue;
        };
        let src_k = match e.source_kind() {
            SourceObservation::Observed(Available::Present(k)) => Some(k),
            _ => None,
        };
        let tgt_k = e.target_kind().present();
        if !matches!(
            (src_k, tgt_k),
            (Some(Kind::File), Some(Kind::File)) | (Some(Kind::Symlink), Some(Kind::Symlink))
        ) {
            continue;
        }
        let sv_s = e
            .source
            .observed()
            .flatten()
            .expect("compatible source side");
        let sv_t = e.target.expect("compatible target side");
        let shape = Shape {
            source: SourceObservation::Observed(Available::Present(src_k.unwrap())),
            target: tgt_k,
        };
        let pure = RecipeComparator::new(recipe)
            .compare(ComparisonInput {
                shape,
                facts: entry_facts_from_view(&e),
                source_path: sv_s.abs,
                target_path: sv_t.abs,
            })
            .unwrap_or_else(|err| panic!("pure replay failed for {recipe:?} {:?}: {err}", e.name));
        assert_eq!(
            pure, e.comparison,
            "pure replay mismatch for {recipe:?} {:?}",
            e.name
        );
    }
}

#[derive(Clone, Copy, Debug)]
enum TerminalFault {
    OpenUnsupported,
    OpenChanged,
    BindingUnsupported,
    BindingUnresolved,
    Domain,
    BindingChangedOnReuse,
    VerifyChanged,
    FinalNameAbsent,
}

impl TerminalFault {
    fn expected(self, recipe: ComparisonRecipe) -> Comparison {
        match self {
            Self::OpenUnsupported => Comparison::Unsupported { code: 901 },
            Self::OpenChanged => Comparison::Unresolved { code: 902 },
            Self::BindingUnsupported if recipe.layout().is_some() => {
                Comparison::Unsupported { code: 903 }
            }
            Self::BindingUnresolved if recipe.layout().is_some() => {
                Comparison::Unresolved { code: 904 }
            }
            Self::Domain if recipe.layout().is_some() => Comparison::Unsupported {
                code: ADDRESS_DOMAIN,
            },
            Self::VerifyChanged => Comparison::Unresolved { code: 905 },
            Self::FinalNameAbsent | Self::BindingChangedOnReuse => Comparison::Unresolved {
                code: OBSERVED_CHANGE,
            },
            _ => Comparison::Equal,
        }
    }
}

struct Count<'a> {
    physical: Physical<'a>,
    opens: AtomicUsize,
    reads: Mutex<Vec<(PathBuf, u64, usize)>>,
    pages: AtomicUsize,
    lists: AtomicUsize,
    mock_layout: bool,
    fail_open: Option<PathBuf>,
    short_reads: bool,
    extra_eof: Option<(PathBuf, usize)>,
    fail_eof: Option<PathBuf>,
    truncate_on_first_read: Option<(PathBuf, u64)>,
    truncated_once: AtomicBool,
    fault: Option<(PathBuf, TerminalFault)>,
    bindings: Mutex<Vec<PathBuf>>,
}

impl<'a> Count<'a> {
    fn new(resources: &'a ObservationResources) -> Self {
        Self {
            physical: Physical::new(resources),
            opens: AtomicUsize::new(0),
            reads: Mutex::new(Vec::new()),
            pages: AtomicUsize::new(0),
            lists: AtomicUsize::new(0),
            mock_layout: false,
            fail_open: None,
            short_reads: false,
            extra_eof: None,
            fail_eof: None,
            truncate_on_first_read: None,
            truncated_once: AtomicBool::new(false),
            fault: None,
            bindings: Mutex::new(Vec::new()),
        }
    }

    fn bytes(&self, path: &Path) -> usize {
        self.reads
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _, _)| p == path)
            .map(|(_, _, n)| n)
            .sum()
    }

    fn extra_eof(&mut self, path: PathBuf, after: usize) {
        self.extra_eof = Some((path, after));
    }

    fn fault(&mut self, path: PathBuf, fault: TerminalFault) {
        self.fault = Some((path, fault));
        self.mock_layout = true;
    }

    fn fault_at(&self, path: &Path) -> Option<TerminalFault> {
        self.fault
            .as_ref()
            .filter(|(p, _)| p == path)
            .map(|(_, f)| *f)
    }
}

impl Acquire for Count<'_> {
    fn list(&self, p: &Path) -> Result<Vec<observe::Entry>, Error> {
        self.lists.fetch_add(1, Ordering::Relaxed);
        self.physical.list(p)
    }
    fn metadata(&self, e: observe::Entry) -> Result<Metadata, Error> {
        self.physical.metadata(e)
    }
    fn root_metadata(&self, p: &Path) -> Result<Metadata, Error> {
        self.physical.root_metadata(p)
    }
    fn path_metadata(&self, p: &Path) -> Result<Metadata, Error> {
        if matches!(self.fault_at(p), Some(TerminalFault::FinalNameAbsent))
            && self.opens.load(Ordering::Relaxed) != 0
        {
            return Err(Error::io(
                p.to_owned(),
                "injected final name",
                std::io::Error::from(std::io::ErrorKind::NotFound),
            ));
        }
        self.physical.path_metadata(p)
    }
    fn link(&self, p: &Path) -> Result<PathBuf, Error> {
        self.physical.link(p)
    }
    fn open_regular(&self, p: &Path, m: &Metadata) -> Result<Observed<RegularFile>, Error> {
        self.opens.fetch_add(1, Ordering::Relaxed);
        match self.fault_at(p) {
            Some(TerminalFault::OpenUnsupported) => return Ok(Observed::Unsupported(901)),
            Some(TerminalFault::OpenChanged) => return Ok(Observed::Unresolved(902)),
            _ => (),
        }
        if self.fail_open.as_deref() == Some(p) {
            return Err(Error::io(
                p.to_owned(),
                "injected open",
                std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "original denied cause",
                ),
            ));
        }
        self.physical.open_regular(p, m)
    }
    fn verify_regular(&self, f: &RegularFile) -> Result<Observed<()>, Error> {
        if matches!(self.fault_at(f.path()), Some(TerminalFault::VerifyChanged)) {
            return Ok(Observed::Unresolved(905));
        }
        self.physical.verify_regular(f)
    }
    fn read_at(&self, f: &RegularFile, b: &mut [u8], at: u64) -> Result<usize, Error> {
        if let Some((path, new_len)) = &self.truncate_on_first_read
            && path == f.path()
            && !self.truncated_once.swap(true, Ordering::Relaxed)
        {
            std::fs::OpenOptions::new()
                .write(true)
                .open(path)
                .unwrap()
                .set_len(*new_len)
                .unwrap();
        }
        if at == f.stamp().len {
            if self.fail_eof.as_deref() == Some(f.path()) {
                return Err(Error::io(
                    f.path().to_owned(),
                    "injected EOF read",
                    std::io::Error::new(std::io::ErrorKind::PermissionDenied, "original EOF cause"),
                ));
            }
            let mut reads = self.reads.lock().unwrap();
            if let Some((path, after)) = &self.extra_eof
                && path == f.path()
                && reads
                    .iter()
                    .filter(|(p, offset, _)| p == path && *offset == at)
                    .count()
                    >= *after
            {
                b[0] = 0x7f;
                reads.push((f.path().to_owned(), at, 1));
                return Ok(1);
            }
        }
        let n = if self.short_reads {
            b.len().min(613)
        } else {
            b.len()
        };
        let got = self.physical.read_at(f, &mut b[..n], at)?;
        self.reads
            .lock()
            .unwrap()
            .push((f.path().to_owned(), at, got));
        Ok(got)
    }
    fn layout_binding(&self, f: &RegularFile) -> Result<Observed<LayoutBinding>, Error> {
        let mut bindings = self.bindings.lock().unwrap();
        let reuse = bindings.iter().any(|p| p == f.path());
        bindings.push(f.path().to_owned());
        drop(bindings);
        match self.fault_at(f.path()) {
            Some(TerminalFault::BindingUnsupported) => return Ok(Observed::Unsupported(903)),
            Some(TerminalFault::BindingUnresolved) => return Ok(Observed::Unresolved(904)),
            _ => (),
        }
        if !self.mock_layout {
            return self.physical.layout_binding(f);
        }
        Ok(Observed::Ready(LayoutBinding {
            domain: LayoutDomain {
                unique_mount: if matches!(self.fault_at(f.path()), Some(TerminalFault::Domain))
                    || (f.path().file_name().unwrap() == "foreign"
                        && f.path().to_string_lossy().contains("target"))
                {
                    43
                } else {
                    42
                },
                filesystem: [7; 16],
            },
            subvolume: if matches!(
                self.fault_at(f.path()),
                Some(TerminalFault::BindingChangedOnReuse)
            ) && reuse
            {
                3
            } else if f.path().to_string_lossy().contains("target") {
                2
            } else {
                1
            },
            inode: f.stamp().inode,
        }))
    }
    fn fiemap_page(
        &self,
        f: &RegularFile,
        start: u64,
        end: u64,
    ) -> Result<Observed<LayoutPage>, Error> {
        self.pages.fetch_add(1, Ordering::Relaxed);
        if !self.mock_layout {
            return self.physical.fiemap_page(f, start, end);
        }
        let len = f.stamp().len;
        if f.path().file_name().unwrap() == "fragmented" {
            return Ok(Observed::Ready(LayoutPage {
                extents: (start..end.min(start + 256))
                    .map(|logical| RawExtent::new(logical, 1_000_000 + logical * 2, 1, 0))
                    .collect(),
            }));
        }
        let early = f.path().file_name().unwrap() == "early"
            && f.path().to_string_lossy().contains("target");
        let late = f.path().file_name().unwrap() == "late"
            && f.path().to_string_lossy().contains("target");
        let split = 65536.min(len);
        let records = if late {
            vec![
                RawExtent::new(0, 1_000_000, split, 0),
                RawExtent::new(split, 2_000_000, len - split, 1),
            ]
        } else {
            vec![RawExtent::new(
                0,
                if early { 3_000_000 } else { 1_000_000 },
                len,
                if f.path().file_name().unwrap() == "encoded" {
                    8
                } else {
                    1 | 0x2000
                },
            )]
        };
        Ok(Observed::Ready(LayoutPage {
            extents: records
                .into_iter()
                .filter(|e| e.logical + e.length > start && e.logical < end)
                .collect(),
        }))
    }
}

fn observe_single(
    source_root: &Path,
    target_root: &Path,
    policy: &RecipePolicy,
    input: &DirectoryInput,
    resources: Arc<ObservationResources>,
    count: &impl Acquire,
) -> GroupObservation<()> {
    let counters = Arc::new(ObservationCounters::new(1));
    let obs = observe_group_using(
        policy,
        source_root,
        Path::new(""),
        None,
        vec![GroupLaneRequest {
            lane: 0,
            sides: Sides::BOTH,
            context: (),
            target_root,
            target_route: None,
        }],
        input,
        Execution::Sequential,
        resources,
        counters,
        count,
    );
    if let Some(lane) = obs.group.lane(0) {
        assert_lane_recipe_parity(&lane, |name| (policy.select)(0, name));
    }
    obs
}

fn observe_multi(
    source_root: &Path,
    targets: &[&Path],
    policy: &RecipePolicy,
    input: &DirectoryInput,
    execution: Execution,
    resources: Arc<ObservationResources>,
    count: &impl Acquire,
) -> GroupObservation<()> {
    let counters = Arc::new(ObservationCounters::new(targets.len()));
    let lanes = targets
        .iter()
        .enumerate()
        .map(|(lane, &target_root)| GroupLaneRequest {
            lane,
            sides: Sides::BOTH,
            context: (),
            target_root,
            target_route: None,
        })
        .collect();
    let obs = observe_group_using(
        policy,
        source_root,
        Path::new(""),
        None,
        lanes,
        input,
        execution,
        resources,
        counters,
        count,
    );
    for lane_id in obs.group.participating_lanes() {
        let lane = obs.group.lane(lane_id).unwrap();
        assert_lane_recipe_parity(&lane, |name| (policy.select)(lane_id, name));
    }
    obs
}

#[test]
fn foreign_domains_unsupported_extents_and_direct_map_limits_never_advance_to_contents() {
    let f = Fixture::new();
    for name in ["foreign", "encoded", "fragmented"] {
        f.both_file(name, &vec![3; 5000]);
    }
    let resources = Arc::new(ObservationResources::default());
    let mut count = Count::new(&resources);
    count.mock_layout = true;
    let recipe = ComparisonRecipe::direct_layout().with_content(ContentCheck::FullHash);
    let policy = RecipePolicy::fixed(recipe);
    let obs = observe_single(
        &f.original,
        &f.target,
        &policy,
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert!(obs.failed_lanes.is_empty());
    let lane = obs.group.lane(0).unwrap();
    assert_eq!(lane.len(), 3);
    for e in lane.entries() {
        let expected = match e.name.to_str().unwrap() {
            "foreign" => Comparison::Unsupported {
                code: ADDRESS_DOMAIN,
            },
            "encoded" => Comparison::Unsupported {
                code: UNSUPPORTED_MAPPING,
            },
            "fragmented" => Comparison::Unresolved {
                code: OBSERVATION_LIMIT,
            },
            other => panic!("unexpected entry {other}"),
        };
        assert_eq!(e.comparison, expected, "entry {:?}", e.name);
        assert_eq!(
            e.terminal_comparison.present().unwrap().comparison(),
            expected
        );
        assert_eq!(e.terminal_comparison.present().unwrap().recipe(), recipe);
    }
    assert!(
        count.reads.lock().unwrap().is_empty(),
        "layout terminal outcomes must never advance to content reads"
    );
}

#[test]
fn terminal_capability_binding_and_change_outcomes_replay_without_skipped_io_or_peer_leakage() {
    for recipe in heavy_recipes() {
        for fault in [
            TerminalFault::OpenUnsupported,
            TerminalFault::OpenChanged,
            TerminalFault::BindingUnsupported,
            TerminalFault::BindingUnresolved,
            TerminalFault::Domain,
            TerminalFault::VerifyChanged,
            TerminalFault::FinalNameAbsent,
        ] {
            for target_side in [false, true] {
                let f = Fixture::new();
                f.both_file("entry", &vec![7; 100_000]);
                let resources = Arc::new(ObservationResources::default());
                let mut count = Count::new(&resources);
                count.fault(
                    if target_side {
                        f.target.join("entry")
                    } else {
                        f.original.join("entry")
                    },
                    fault,
                );
                let policy =
                    RecipePolicy::by_lane(vec![recipe, ComparisonRecipe::stat(StatChecks::SIZE)]);
                let obs = observe_multi(
                    &f.original,
                    &[f.target.as_path(), f.target.as_path()],
                    &policy,
                    &DirectoryInput::Physical,
                    Execution::Sequential,
                    Arc::clone(&resources),
                    &count,
                );
                assert!(
                    obs.failed_lanes.is_empty(),
                    "{recipe:?} {fault:?} {target_side}"
                );

                let lane0 = obs.group.lane(0).unwrap();
                let entry0 = lane0.entry(0);
                let expected = fault.expected(recipe);
                assert_eq!(
                    entry0.comparison, expected,
                    "{recipe:?} {fault:?} {target_side}"
                );
                assert_eq!(
                    entry0.terminal_comparison.is_present(),
                    expected != Comparison::Equal
                );

                // Peer lane using `StatChecks::SIZE` must stay completely isolated with zero leaked comparison facts.
                let peer = obs.group.lane(1).unwrap();
                let peer_entry = peer.entry(0);
                assert_eq!(peer_entry.comparison, Comparison::Equal);
                assert_eq!(peer_entry.terminal_comparison, Available::NotRequested);
                assert!(peer_entry.paired_comparison.is_not_requested());
                assert!(
                    peer_entry
                        .source
                        .observed()
                        .unwrap()
                        .unwrap()
                        .comparison
                        .is_not_requested()
                );

                match fault {
                    TerminalFault::OpenUnsupported | TerminalFault::OpenChanged => {
                        assert_eq!(
                            count.opens.load(Ordering::Relaxed),
                            if target_side { 2 } else { 1 }
                        );
                        assert!(count.reads.lock().unwrap().is_empty());
                        assert_eq!(count.pages.load(Ordering::Relaxed), 0);
                    }
                    TerminalFault::BindingUnsupported
                    | TerminalFault::BindingUnresolved
                    | TerminalFault::Domain
                        if recipe.layout().is_some() =>
                    {
                        assert_eq!(count.pages.load(Ordering::Relaxed), 0);
                        assert!(count.reads.lock().unwrap().is_empty());
                        assert_eq!(
                            count.bindings.lock().unwrap().len(),
                            if target_side || matches!(fault, TerminalFault::Domain) {
                                2
                            } else {
                                1
                            }
                        );
                    }
                    _ => (),
                }
            }
        }
    }
}

#[test]
fn changed_source_layout_binding_refuses_cached_evidence_and_replays_the_reason() {
    let f = Fixture::new();
    f.both_file("entry", &vec![7; 100_000]);
    for recipe in [
        ComparisonRecipe::layout_hash(),
        ComparisonRecipe::layout_hash().with_layout(LayoutCheck::FullHash),
        ComparisonRecipe::direct_layout(),
    ] {
        let resources = Arc::new(ObservationResources::default());
        let mut count = Count::new(&resources);
        count.fault(
            f.original.join("entry"),
            TerminalFault::BindingChangedOnReuse,
        );
        let policy = RecipePolicy::fixed(recipe);
        let obs = observe_multi(
            &f.original,
            &[f.target.as_path(), f.target.as_path()],
            &policy,
            &DirectoryInput::Physical,
            Execution::Sequential,
            Arc::clone(&resources),
            &count,
        );
        assert!(obs.failed_lanes.is_empty());
        assert_eq!(
            obs.group.lane(0).unwrap().entry(0).comparison,
            Comparison::Equal
        );
        assert_eq!(
            obs.group.lane(1).unwrap().entry(0).comparison,
            TerminalFault::BindingChangedOnReuse.expected(recipe)
        );
        assert_eq!(count.pages.load(Ordering::Relaxed), 2);
        assert_eq!(count.bindings.lock().unwrap().len(), 3);
    }
}

#[test]
fn names_pruned_omitted_size_rejected_and_structural_open_nothing() {
    let f = Fixture::new();
    f.both_file("file", b"same");
    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);

    // 1. Stat-only recipe opens nothing.
    let stat_obs = observe_single(
        &f.original,
        &f.target,
        &RecipePolicy::fixed(ComparisonRecipe::stat_key()),
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert!(stat_obs.failed_lanes.is_empty());
    assert_eq!(
        stat_obs.group.lane(0).unwrap().entry(0).comparison,
        Comparison::Equal
    );

    // 2. Pre-stat NameAdmission::Prune runs no recipe and opens nothing.
    let pruned_obs = observe_single(
        &f.original,
        &f.target,
        &RecipePolicy::pruned(),
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert!(pruned_obs.failed_lanes.is_empty());
    assert_eq!(pruned_obs.group.lane(0).unwrap().len(), 0);
    assert_eq!(pruned_obs.group.lane(0).unwrap().pruned_names(), 1);

    // 3. Assessment::Omit runs no recipe and opens nothing.
    let omit_obs = observe_single(
        &f.original,
        &f.target,
        &RecipePolicy::omitted(),
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert!(omit_obs.failed_lanes.is_empty());
    assert_eq!(
        omit_obs.group.lane(0).unwrap().entry(0).comparison,
        Comparison::NotAssessed
    );
    assert!(omit_obs.group.lane(0).unwrap().entry(0).omitted);

    // 4. Size mismatch rejects at cheap stage without opening files.
    file(&f.target.join("file"), b"larger");
    let size_obs = observe_single(
        &f.original,
        &f.target,
        &RecipePolicy::fixed(ComparisonRecipe::content_hash()),
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert_eq!(
        size_obs.group.lane(0).unwrap().entry(0).comparison,
        Comparison::Different
    );

    // 5. Structural mismatch (file vs directory) rejects without opening files.
    std::fs::remove_file(f.target.join("file")).unwrap();
    std::fs::create_dir(f.target.join("file")).unwrap();
    let struct_obs = observe_single(
        &f.original,
        &f.target,
        &RecipePolicy::fixed(ComparisonRecipe::content_hash()),
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert_eq!(
        struct_obs.group.lane(0).unwrap().entry(0).comparison,
        Comparison::Different
    );

    assert_eq!(count.opens.load(Ordering::Relaxed), 0);
    assert!(count.reads.lock().unwrap().is_empty());
    assert_eq!(count.pages.load(Ordering::Relaxed), 0);
}

#[cfg(unix)]
#[test]
fn heavy_recipes_keep_literal_symlinks_without_opening_referents() {
    let f = Fixture::new();
    std::os::unix::fs::symlink("missing-one", f.original.join("link")).unwrap();
    std::os::unix::fs::symlink("missing-two", f.target.join("link")).unwrap();
    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);
    let recipe = ComparisonRecipe::layout_hash().with_content(ContentCheck::FullHash);
    let policy = RecipePolicy::fixed(recipe);
    let obs = observe_single(
        &f.original,
        &f.target,
        &policy,
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert!(obs.failed_lanes.is_empty());
    assert_eq!(
        obs.group.lane(0).unwrap().entry(0).comparison,
        Comparison::Different
    );
    assert_eq!(count.opens.load(Ordering::Relaxed), 0);
    assert_eq!(count.pages.load(Ordering::Relaxed), 0);
}

#[test]
fn contents_samples_full_and_exact_early_late_equal_short_empty_sparse() {
    use xxhash_rust::xxh3::xxh3_128;

    for prefix in [SampleBytes::KIB16, SampleBytes::KIB32] {
        let f = Fixture::new();
        for (name, len) in [
            ("early", 150_000),
            ("late", 150_000),
            ("equal", 150_000),
            ("short", 7),
            ("empty", 0),
            ("sparse", 150_000),
        ] {
            if name == "sparse" {
                for path in [f.original.join(name), f.target.join(name)] {
                    std::fs::File::create(path)
                        .unwrap()
                        .set_len(len as u64)
                        .unwrap();
                }
            } else {
                f.both_file(name, &vec![17; len]);
            }
        }
        for (name, at) in [("early", 0), ("late", 149_999)] {
            let mut b = std::fs::read(f.target.join(name)).unwrap();
            b[at] ^= 1;
            file(&f.target.join(name), &b);
        }
        let resources = Arc::new(ObservationResources::default());
        let mut count = Count::new(&resources);
        count.short_reads = true;
        let recipe =
            ComparisonRecipe::content_hash().with_content(ContentCheck::SampledHash(prefix));
        let obs = observe_single(
            &f.original,
            &f.target,
            &RecipePolicy::fixed(recipe),
            &DirectoryInput::Physical,
            Arc::clone(&resources),
            &count,
        );
        assert!(obs.failed_lanes.is_empty());
        let lane = obs.group.lane(0).unwrap();
        for e in lane.entries() {
            let mismatch = e.name == "early" || e.name == "late";
            assert_eq!(
                e.comparison,
                if mismatch {
                    Comparison::Different
                } else {
                    Comparison::Equal
                }
            );
            let sf = e
                .source
                .observed()
                .unwrap()
                .unwrap()
                .comparison
                .present()
                .unwrap();
            if e.name == "early" {
                assert!(
                    sf.content_full.is_none(),
                    "early sample mismatch must short-circuit before FullDigest"
                );
                assert_eq!(count.bytes(&f.target.join("early")), prefix.get() as usize);
            } else {
                let Observed::Ready(full) = sf.content_full.as_ref().unwrap() else {
                    panic!("expected Ready full digest for {:?}", e.name);
                };
                assert_eq!(
                    full.xxh3_128,
                    xxh3_128(&std::fs::read(f.original.join(e.name)).unwrap())
                );
            }
        }
        assert_eq!(count.pages.load(Ordering::Relaxed), 0);

        for check in [ContentCheck::FullHash, ContentCheck::ExactBytes] {
            let obs = observe_single(
                &f.original,
                &f.target,
                &RecipePolicy::fixed(recipe.with_content(check)),
                &DirectoryInput::Physical,
                Arc::clone(&resources),
                &count,
            );
            assert!(obs.failed_lanes.is_empty());
            let different = obs
                .group
                .lane(0)
                .unwrap()
                .entries()
                .filter(|e| e.comparison == Comparison::Different)
                .count();
            assert_eq!(different, 2, "check={check:?}");
        }
    }
}

#[test]
fn actual_eof_is_required_for_empty_short_full_and_exact_contents() {
    let f = Fixture::new();
    for (name, len) in [("empty", 0), ("short", 7), ("long", 100_000)] {
        f.both_file(name, &vec![7; len]);
    }
    for check in [
        ContentCheck::SampledHash(SampleBytes::KIB16),
        ContentCheck::FullHash,
        ContentCheck::ExactBytes,
    ] {
        for name in ["empty", "short", "long"] {
            for root in [&f.original, &f.target] {
                let resources = Arc::new(ObservationResources::default());
                let mut count = Count::new(&resources);
                count.extra_eof(root.join(name), 0);
                let recipe = ComparisonRecipe::content_hash().with_content(check);
                let obs = observe_single(
                    &f.original,
                    &f.target,
                    &RecipePolicy::fixed(recipe),
                    &DirectoryInput::Physical,
                    Arc::clone(&resources),
                    &count,
                );
                assert!(obs.failed_lanes.is_empty());
                for e in obs.group.lane(0).unwrap().entries() {
                    assert_eq!(
                        e.comparison,
                        if e.name == name {
                            Comparison::Unresolved {
                                code: OBSERVED_CHANGE,
                            }
                        } else {
                            Comparison::Equal
                        },
                        "{check:?} {root:?} {name}"
                    );
                }
            }
        }
    }

    // Read error during EOF probe propagates with original I/O cause.
    let resources = Arc::new(ObservationResources::default());
    let mut count = Count::new(&resources);
    count.fail_eof = Some(f.original.join("empty"));
    let obs = observe_single(
        &f.original,
        &f.target,
        &RecipePolicy::fixed(ComparisonRecipe::exact_bytes()),
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert_eq!(obs.failed_lanes.len(), 1);
    assert_eq!(obs.failed_lanes[0].stage, "compare");
    assert!(
        matches!(
            obs.failed_lanes[0].error.as_ref(),
            Error::Io { operation: "injected EOF read", source, .. }
            if source.kind() == std::io::ErrorKind::PermissionDenied && source.to_string() == "original EOF cause"
        ),
        "unexpected error: {:?}",
        obs.failed_lanes[0].error
    );
}

#[test]
fn reused_complete_source_proof_rechecks_eof_without_rereading_contents() {
    let f = Fixture::new();
    f.both_file("entry", &vec![7; 100_000]);
    let second = f.root.join("second");
    std::fs::create_dir(&second).unwrap();
    file(&second.join("entry"), &vec![7; 100_000]);

    for check in [
        ContentCheck::SampledHash(SampleBytes::KIB16),
        ContentCheck::FullHash,
    ] {
        let resources = Arc::new(ObservationResources::default());
        let mut count = Count::new(&resources);
        count.extra_eof(f.original.join("entry"), 1);
        let recipe = ComparisonRecipe::content_hash().with_content(check);
        let policy = RecipePolicy::fixed(recipe);
        let obs = observe_multi(
            &f.original,
            &[f.target.as_path(), second.as_path()],
            &policy,
            &DirectoryInput::Physical,
            Execution::Sequential,
            Arc::clone(&resources),
            &count,
        );
        assert!(obs.failed_lanes.is_empty());
        assert_eq!(
            obs.group.lane(0).unwrap().entry(0).comparison,
            Comparison::Equal
        );
        assert_eq!(
            obs.group.lane(1).unwrap().entry(0).comparison,
            Comparison::Unresolved {
                code: OBSERVED_CHANGE
            }
        );
        assert_eq!(count.bytes(&f.original.join("entry")), 100_001);
        assert_eq!(
            count.bytes(&second.join("entry")),
            if matches!(check, ContentCheck::SampledHash(_)) {
                16384
            } else {
                0
            }
        );
    }
}

#[test]
fn rejected_prefix_does_not_probe_eof_or_scan_the_suffix() {
    let f = Fixture::new();
    f.both_file("entry", &vec![7; 100_000]);
    file(&f.target.join("entry"), &vec![8; 100_000]);
    let resources = Arc::new(ObservationResources::default());
    let mut count = Count::new(&resources);
    count.fail_eof = Some(f.original.join("entry"));
    let obs = observe_single(
        &f.original,
        &f.target,
        &RecipePolicy::fixed(ComparisonRecipe::content_hash()),
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert!(obs.failed_lanes.is_empty());
    assert_eq!(
        obs.group.lane(0).unwrap().entry(0).comparison,
        Comparison::Different
    );
    assert_eq!(count.bytes(&f.original.join("entry")), 16384);
    assert_eq!(count.bytes(&f.target.join("entry")), 16384);
    assert!(
        !count
            .reads
            .lock()
            .unwrap()
            .iter()
            .any(|(_, offset, _)| *offset >= 100_000)
    );
}

#[test]
fn shrinking_file_mid_read_returns_unresolved_across_content_recipes() {
    for check in [
        ContentCheck::SampledHash(SampleBytes::KIB16),
        ContentCheck::FullHash,
        ContentCheck::ExactBytes,
    ] {
        for shrink_target in [false, true] {
            let f = Fixture::new();
            f.both_file("entry", &vec![5; 100_000]);
            let resources = Arc::new(ObservationResources::default());
            let mut count = Count::new(&resources);
            let victim = if shrink_target {
                f.target.join("entry")
            } else {
                f.original.join("entry")
            };
            count.truncate_on_first_read = Some((victim, 128));
            let recipe = ComparisonRecipe::content_hash().with_content(check);
            let obs = observe_single(
                &f.original,
                &f.target,
                &RecipePolicy::fixed(recipe),
                &DirectoryInput::Physical,
                Arc::clone(&resources),
                &count,
            );
            assert!(
                obs.failed_lanes.is_empty(),
                "{check:?} shrink_target={shrink_target}"
            );
            let entry = obs.group.lane(0).unwrap().entry(0);
            assert_eq!(
                entry.comparison,
                Comparison::Unresolved {
                    code: OBSERVED_CHANGE
                },
                "{check:?} shrink_target={shrink_target}"
            );
            assert_eq!(
                entry.terminal_comparison.present().unwrap().comparison(),
                Comparison::Unresolved {
                    code: OBSERVED_CHANGE
                }
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn procfs_zero_stat_size_is_not_empty_content_equality() {
    let proc_version = Path::new("/proc/version");
    if !proc_version.exists() {
        eprintln!("SKIP procfs EOF regression: /proc/version unavailable");
        return;
    }
    assert!(!std::fs::read(proc_version).unwrap().is_empty());

    let f = Fixture::new();
    // Target has a real empty 0-byte `version` file matching procfs's `st_size == 0`.
    file(&f.target.join("version"), b"");
    let mut map = BTreeMap::new();
    map.insert(
        PathBuf::new(),
        vec![DeclaredEntry {
            name: "version".into(),
            source_requested: true,
            target_requested: true,
        }],
    );
    let declared = DirectoryInput::DeclaredExact(map);

    for check in [
        ContentCheck::SampledHash(SampleBytes::KIB16),
        ContentCheck::FullHash,
        ContentCheck::ExactBytes,
    ] {
        let recipe = ComparisonRecipe::content_hash().with_content(check);
        let policy = RecipePolicy::fixed(recipe);
        let resources = Arc::new(ObservationResources::default());
        let counters = Arc::new(ObservationCounters::new(1));
        #[cfg(feature = "phase-diagnostics")]
        let run = crate::PhaseRunRecorder::new(crate::PhaseRecorderConfig::default()).unwrap();
        #[cfg(feature = "phase-diagnostics")]
        let obs = crate::observe_group_with_phases(
            &policy,
            Path::new("/proc"),
            Path::new(""),
            None,
            vec![GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            }],
            &declared,
            Execution::Sequential,
            Arc::clone(&resources),
            Arc::clone(&counters),
            Some(&run.context()),
        );
        #[cfg(not(feature = "phase-diagnostics"))]
        let obs = crate::observe_group(
            &policy,
            Path::new("/proc"),
            Path::new(""),
            None,
            vec![GroupLaneRequest {
                lane: 0,
                sides: Sides::BOTH,
                context: (),
                target_root: &f.target,
                target_route: None,
            }],
            &declared,
            Execution::Sequential,
            Arc::clone(&resources),
            Arc::clone(&counters),
        );
        assert!(obs.failed_lanes.is_empty(), "{check:?}");
        let lane = obs.group.lane(0).unwrap();
        assert_lane_recipe_parity(&lane, |_| Some(recipe));
        assert_eq!(
            lane.entry(0).comparison,
            Comparison::Unresolved {
                code: OBSERVED_CHANGE
            },
            "{check:?}"
        );
        #[cfg(feature = "phase-diagnostics")]
        {
            assert_eq!(
                run.snapshot()
                    .work_count(crate::PhaseWorkCounter::ContentReads),
                1,
                "{check:?}"
            );
            assert_eq!(
                run.snapshot()
                    .work_count(crate::PhaseWorkCounter::ContentBytes),
                1,
                "{check:?}"
            );
        }
    }
}

#[test]
fn compact_facts_survive_lane_enrichment_without_rereads() {
    let f = Fixture::new();
    f.both_file("entry", b"matching");
    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);
    let mut obs = observe_single(
        &f.original,
        &f.target,
        &RecipePolicy::fixed(ComparisonRecipe::content_hash()),
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &count,
    );
    assert!(obs.failed_lanes.is_empty());
    let _ = obs
        .group
        .lane_mut(0)
        .unwrap()
        .enrich_donor_attributes(0)
        .unwrap();
    let _ = obs
        .group
        .lane_mut(0)
        .unwrap()
        .enrich_target_attributes(0)
        .unwrap();
    let lane = obs.group.lane(0).unwrap();
    let entry = lane.entry(0);
    assert!(
        entry
            .source
            .observed()
            .unwrap()
            .unwrap()
            .comparison
            .present()
            .unwrap()
            .content_full
            .is_some()
    );
    assert!(
        entry
            .target
            .unwrap()
            .comparison
            .present()
            .unwrap()
            .content_full
            .is_some()
    );
    assert_eq!(count.bytes(&f.target.join("entry")), 8);
}

#[test]
fn joined_heterogeneous_recipes_share_source_full_but_not_cross_call() {
    let f = Fixture::new();
    f.both_file("entry", &vec![3; 100_000]);
    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);
    let policy = RecipePolicy::by_lane(vec![
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash),
        ComparisonRecipe::content_hash()
            .with_content(ContentCheck::SampledHash(SampleBytes::KIB32)),
    ]);

    for times in 1..=2 {
        let obs = observe_multi(
            &f.original,
            &[f.target.as_path(), f.target.as_path(), f.target.as_path()],
            &policy,
            &DirectoryInput::Physical,
            Execution::Sequential,
            Arc::clone(&resources),
            &count,
        );
        assert!(obs.failed_lanes.is_empty());
        for lane_id in 0..3 {
            assert_eq!(
                obs.group.lane(lane_id).unwrap().entry(0).comparison,
                Comparison::Equal
            );
        }
        assert_eq!(
            count.bytes(&f.original.join("entry")),
            times * (100_000 + 32_768)
        );
        assert!(
            obs.group
                .lane(1)
                .unwrap()
                .entry(0)
                .source
                .observed()
                .unwrap()
                .unwrap()
                .comparison
                .present()
                .unwrap()
                .content_sample
                .is_none(),
            "FullHash lane must not leak Lane 0's SampleDigest"
        );
    }
}

#[test]
fn cross_lane_source_memo_reuse_masks_weaker_lanes_and_retains_terminal_evidence() {
    let f = Fixture::new();
    let target_b = f.root.join("target-b");
    let target_c = f.root.join("target-c");
    std::fs::create_dir(&target_b).unwrap();
    std::fs::create_dir(&target_c).unwrap();

    // Same size + same mtime, differing late byte in target_b & target_c, identical in f.target.
    let orig_bytes = vec![0x22; 100_000];
    let mut diff_bytes = orig_bytes.clone();
    diff_bytes[99_999] ^= 1;

    file(&f.original.join("shared.bin"), &orig_bytes);
    file(&f.target.join("shared.bin"), &diff_bytes);
    file(&target_b.join("shared.bin"), &diff_bytes);
    file(&target_c.join("shared.bin"), &orig_bytes);
    let ts = timestamp();
    for p in [
        f.original.join("shared.bin"),
        f.target.join("shared.bin"),
        target_b.join("shared.bin"),
        target_c.join("shared.bin"),
    ] {
        set_time(&p, ts);
    }

    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);
    // Lane 0: StatKey (weakest), Lane 1: ExactBytes, Lane 2: SampledHash(KIB16), Lane 3: FullHash.
    let policy = RecipePolicy::by_lane(vec![
        ComparisonRecipe::stat_key(),
        ComparisonRecipe::exact_bytes(),
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash),
    ]);
    let obs = observe_multi(
        &f.original,
        &[
            f.target.as_path(),
            target_b.as_path(),
            target_c.as_path(),
            target_c.as_path(),
        ],
        &policy,
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        &count,
    );
    assert!(obs.failed_lanes.is_empty());

    // Lane 0 (StatKey): Equal despite different late byte, ZERO leaked comparison/paired/terminal facts!
    let e0 = obs.group.lane(0).unwrap().entry(0);
    assert_eq!(e0.comparison, Comparison::Equal);
    assert!(
        e0.source
            .observed()
            .unwrap()
            .unwrap()
            .comparison
            .is_not_requested()
    );
    assert!(e0.target.unwrap().comparison.is_not_requested());
    assert!(e0.paired_comparison.is_not_requested());
    assert!(e0.terminal_comparison.is_not_requested());

    // Lane 1 (ExactBytes): Different with paired content_exact=Ready(false), no digest witnesses leaked.
    let e1 = obs.group.lane(1).unwrap().entry(0);
    assert_eq!(e1.comparison, Comparison::Different);
    assert_eq!(
        e1.paired_comparison.present().unwrap().content_exact,
        Some(Observed::Ready(false))
    );
    assert!(
        e1.source
            .observed()
            .unwrap()
            .unwrap()
            .comparison
            .present()
            .unwrap()
            .content_full
            .is_none()
    );
    assert!(e1.terminal_comparison.is_not_requested());

    // Lane 2 (SampledHash) & Lane 3 (FullHash): Equal, sharing the single source full-hash read!
    let e2 = obs.group.lane(2).unwrap().entry(0);
    let e3 = obs.group.lane(3).unwrap().entry(0);
    assert_eq!(e2.comparison, Comparison::Equal);
    assert_eq!(e3.comparison, Comparison::Equal);
    assert!(
        e2.source
            .observed()
            .unwrap()
            .unwrap()
            .comparison
            .present()
            .unwrap()
            .content_sample
            .is_some()
    );
    assert!(
        e2.source
            .observed()
            .unwrap()
            .unwrap()
            .comparison
            .present()
            .unwrap()
            .content_full
            .is_some()
    );
    assert!(
        e3.source
            .observed()
            .unwrap()
            .unwrap()
            .comparison
            .present()
            .unwrap()
            .content_sample
            .is_none()
    );
    assert!(
        e3.source
            .observed()
            .unwrap()
            .unwrap()
            .comparison
            .present()
            .unwrap()
            .content_full
            .is_some()
    );
    // ExactBytes reads source once (100_000), SampledHash+FullHash share one full pass (100_000) -> 200_000 total!
    assert_eq!(count.bytes(&f.original.join("shared.bin")), 200_000);
}

#[test]
fn source_optional_open_error_is_shared_and_does_not_poison_stat_lane() {
    let f = Fixture::new();
    f.both_file("entry", b"equal");
    let resources = Arc::new(ObservationResources::default());
    let mut count = Count::new(&resources);
    count.fail_open = Some(f.original.join("entry"));
    let policy = RecipePolicy::by_lane(vec![
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::stat(StatChecks::SIZE),
    ]);
    let obs = observe_multi(
        &f.original,
        &[f.target.as_path(), f.target.as_path(), f.target.as_path()],
        &policy,
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        &count,
    );
    assert_eq!(obs.failed_lanes.len(), 2);
    assert_eq!(obs.failed_lanes[0].lane, 0);
    assert_eq!(obs.failed_lanes[1].lane, 1);
    assert!(Arc::ptr_eq(
        &obs.failed_lanes[0].error,
        &obs.failed_lanes[1].error
    ));
    assert!(matches!(
        obs.failed_lanes[0].error.as_ref(),
        Error::Io { path, source, .. } if *path == f.original.join("entry") && source.kind() == std::io::ErrorKind::PermissionDenied
    ));
    let lane2 = obs.group.lane(2).unwrap();
    assert_eq!(lane2.entry(0).comparison, Comparison::Equal);
    assert_eq!(count.opens.load(Ordering::Relaxed), 1);
}

#[test]
fn layouts_sample_full_and_direct_share_canonical_meaning_and_skip_contents() {
    let f = Fixture::new();
    for n in ["early", "late", "equal", "empty"] {
        f.both_file(n, &vec![0; if n == "empty" { 0 } else { 150_000 }]);
    }
    let resources = Arc::new(ObservationResources::default());
    let mut count = Count::new(&resources);
    count.mock_layout = true;
    let mut digests = Vec::new();
    for check in [
        LayoutCheck::SampledHash(SampleBytes::KIB16),
        LayoutCheck::FullHash,
        LayoutCheck::Direct,
    ] {
        let recipe = ComparisonRecipe::layout_hash()
            .with_layout(check)
            .with_content(ContentCheck::FullHash);
        let obs = observe_single(
            &f.original,
            &f.target,
            &RecipePolicy::fixed(recipe),
            &DirectoryInput::Physical,
            Arc::clone(&resources),
            &count,
        );
        assert!(obs.failed_lanes.is_empty());
        let lane = obs.group.lane(0).unwrap();
        let different = lane
            .entries()
            .filter(|e| e.comparison == Comparison::Different)
            .count();
        assert_eq!(different, 2, "{check:?}");
        for e in lane.entries() {
            let sf = e
                .source
                .observed()
                .unwrap()
                .unwrap()
                .comparison
                .present()
                .unwrap();
            if e.comparison == Comparison::Different {
                assert!(sf.content_full.is_none());
            }
            if check == LayoutCheck::SampledHash(SampleBytes::KIB16) && e.name == "early" {
                assert!(sf.layout_full.is_none());
            }
            if e.name == "equal" && check != LayoutCheck::Direct {
                digests.push(sf.layout_full.clone());
            }
        }
    }
    assert_eq!(digests[0], digests[1]);
}

#[test]
fn bounded_prefix_eviction_rereads_instead_of_hashing_only_the_suffix() {
    let f = Fixture::new();
    let second = f.root.join("second");
    std::fs::create_dir(&second).unwrap();
    for i in 0..12 {
        let n = format!("file-{i:02}");
        f.both_file(&n, &vec![3; 100_000]);
        file(&second.join(&n), &vec![3; 100_000]);
        let mut b = vec![3; 100_000];
        b[0] = 4;
        file(&f.target.join(n), &b);
    }
    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);
    let policy = RecipePolicy::fixed(ComparisonRecipe::content_hash());
    let obs = observe_multi(
        &f.original,
        &[f.target.as_path(), second.as_path()],
        &policy,
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        &count,
    );
    assert!(obs.failed_lanes.is_empty());
    assert_eq!(
        obs.group
            .lane(0)
            .unwrap()
            .entries()
            .filter(|e| e.comparison == Comparison::Different)
            .count(),
        12
    );
    assert_eq!(
        obs.group
            .lane(1)
            .unwrap()
            .entries()
            .filter(|e| e.comparison == Comparison::Equal)
            .count(),
        12
    );
    for i in 0..12 {
        assert_eq!(
            count.bytes(&f.original.join(format!("file-{i:02}"))),
            100_000 + if i < 4 { 16384 } else { 0 }
        );
    }
}

#[cfg(unix)]
#[test]
fn opened_object_replacement_symlink_fifo_and_truncation_are_unresolved() {
    let f = Fixture::new();
    let path = f.original.join("file");
    file(&path, b"original");
    let expected = std::fs::symlink_metadata(&path).unwrap();
    let Observed::Ready(open) = RegularFile::open(&path, &expected).unwrap() else {
        panic!("expected Ready open")
    };
    let moved = f.original.join("moved");
    std::fs::rename(&path, &moved).unwrap();
    file(&path, b"original");
    assert_eq!(
        open.verify().unwrap(),
        Observed::Unresolved(OBSERVED_CHANGE)
    );
    assert!(matches!(
        RegularFile::open(&path, &expected).unwrap(),
        Observed::Unresolved(OBSERVED_CHANGE)
    ));
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    assert!(matches!(
        RegularFile::open(&path, &expected).unwrap(),
        Observed::Unresolved(OBSERVED_CHANGE)
    ));
    std::fs::remove_file(&path).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert!(matches!(
        RegularFile::open(&path, &expected).unwrap(),
        Observed::Unresolved(OBSERVED_CHANGE)
    ));
    std::fs::OpenOptions::new()
        .write(true)
        .open(&moved)
        .unwrap()
        .set_len(2)
        .unwrap();
    assert_eq!(
        open.verify().unwrap(),
        Observed::Unresolved(OBSERVED_CHANGE)
    );
}

#[test]
fn declared_exact_matches_physical_parity_under_comparison_recipes() {
    let f = Fixture::new();
    let equal_bytes = vec![0x41; 80_000];
    let mut early_diff = equal_bytes.clone();
    early_diff[5] ^= 1;
    let mut late_diff = equal_bytes.clone();
    late_diff[79_999] ^= 1;

    f.both_file("equal", &equal_bytes);
    file(&f.original.join("early"), &equal_bytes);
    file(&f.target.join("early"), &early_diff);
    file(&f.original.join("late"), &equal_bytes);
    file(&f.target.join("late"), &late_diff);
    file(&f.original.join("sizediff"), b"short");
    file(&f.target.join("sizediff"), b"longer-file");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("target-a", f.original.join("link")).unwrap();
        std::os::unix::fs::symlink("target-b", f.target.join("link")).unwrap();
    }
    let ts = timestamp();
    for name in ["equal", "early", "late"] {
        set_time(&f.original.join(name), ts);
        set_time(&f.target.join(name), ts);
    }

    let mut names = vec!["early", "equal", "late", "sizediff"];
    #[cfg(unix)]
    names.push("link");
    let declared_entries: Vec<DeclaredEntry> = names
        .iter()
        .map(|n| DeclaredEntry {
            name: (*n).into(),
            source_requested: true,
            target_requested: true,
        })
        .collect();
    let mut map = BTreeMap::new();
    map.insert(PathBuf::new(), declared_entries);
    let declared = DirectoryInput::DeclaredExact(map);

    for recipe in [
        ComparisonRecipe::stat_key(),
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash),
        ComparisonRecipe::exact_bytes(),
        ComparisonRecipe::layout_hash(),
        ComparisonRecipe::direct_layout(),
    ] {
        let resources = Arc::new(ObservationResources::default());
        let mut phys_count = Count::new(&resources);
        let mut decl_count = Count::new(&resources);
        phys_count.mock_layout = true;
        decl_count.mock_layout = true;
        let policy = RecipePolicy::fixed(recipe);

        let phys = observe_single(
            &f.original,
            &f.target,
            &policy,
            &DirectoryInput::Physical,
            Arc::clone(&resources),
            &phys_count,
        );
        let decl = observe_single(
            &f.original,
            &f.target,
            &policy,
            &declared,
            Arc::clone(&resources),
            &decl_count,
        );
        assert!(phys.failed_lanes.is_empty());
        assert!(decl.failed_lanes.is_empty());
        assert_eq!(
            decl_count.lists.load(Ordering::Relaxed),
            0,
            "DeclaredExact must issue zero readdir calls"
        );
        assert_eq!(phys_count.lists.load(Ordering::Relaxed), 2);

        let p_lane = phys.group.lane(0).unwrap();
        let d_lane = decl.group.lane(0).unwrap();
        assert_eq!(p_lane.len(), d_lane.len());
        for (pe, de) in p_lane.entries().zip(d_lane.entries()) {
            assert_eq!(pe.name, de.name);
            assert_eq!(
                pe.comparison, de.comparison,
                "parity mismatch for {recipe:?} {:?}",
                pe.name
            );
            assert_eq!(
                pe.terminal_comparison.present(),
                de.terminal_comparison.present()
            );
            assert_eq!(
                pe.paired_comparison
                    .present()
                    .map(|p| (p.content_exact.clone(), p.layout_direct.clone())),
                de.paired_comparison
                    .present()
                    .map(|p| (p.content_exact.clone(), p.layout_direct.clone())),
                "paired comparison parity mismatch for {recipe:?} {:?}",
                pe.name
            );
            let ps = pe.source.observed().unwrap().unwrap().comparison.present();
            let ds = de.source.observed().unwrap().unwrap().comparison.present();
            assert_eq!(
                ps.map(|s| (
                    &s.content_sample,
                    &s.content_full,
                    &s.layout_sample,
                    &s.layout_full
                )),
                ds.map(|s| (
                    &s.content_sample,
                    &s.content_full,
                    &s.layout_sample,
                    &s.layout_full
                ))
            );
        }
    }

    // Also verify DeclaredExact vs Physical parity on EOF growth (`Unresolved`).
    let resources = Arc::new(ObservationResources::default());
    let mut phys_count = Count::new(&resources);
    let mut decl_count = Count::new(&resources);
    phys_count.extra_eof(f.original.join("equal"), 0);
    decl_count.extra_eof(f.original.join("equal"), 0);
    let policy = RecipePolicy::fixed(ComparisonRecipe::exact_bytes());
    let phys = observe_single(
        &f.original,
        &f.target,
        &policy,
        &DirectoryInput::Physical,
        Arc::clone(&resources),
        &phys_count,
    );
    let decl = observe_single(
        &f.original,
        &f.target,
        &policy,
        &declared,
        Arc::clone(&resources),
        &decl_count,
    );
    let p_eq = phys
        .group
        .lane(0)
        .unwrap()
        .entries()
        .find(|e| e.name == "equal")
        .unwrap();
    let d_eq = decl
        .group
        .lane(0)
        .unwrap()
        .entries()
        .find(|e| e.name == "equal")
        .unwrap();
    assert_eq!(
        p_eq.comparison,
        Comparison::Unresolved {
            code: OBSERVED_CHANGE
        }
    );
    assert_eq!(
        d_eq.comparison,
        Comparison::Unresolved {
            code: OBSERVED_CHANGE
        }
    );
}

#[cfg(feature = "phase-diagnostics")]
#[test]
fn reached_diagnostics_count_actual_bytes_source_reuse_and_idle_bounds() {
    use diff_dirs_measure_phases::{RecorderConfig, RunRecorder, WorkCounter as W};

    let f = Fixture::new();
    f.both_file("entry", &vec![9; 100_000]);
    let second = f.root.join("second");
    std::fs::create_dir(&second).unwrap();
    file(&second.join("entry"), &vec![9; 100_000]);
    file(&f.target.join("entry"), &vec![8; 100_000]);

    let run = RunRecorder::new(RecorderConfig {
        coverage: "selected-comparisons-v1",
        ..RecorderConfig::default()
    })
    .unwrap();
    let resources = Arc::new(ObservationResources::default());
    let counters = Arc::new(ObservationCounters::new(2));
    let policy = RecipePolicy::fixed(ComparisonRecipe::content_hash());
    let obs = crate::observe_group_with_phases(
        &policy,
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
                target_root: &second,
                target_route: None,
            },
        ],
        &DirectoryInput::Physical,
        Execution::Sequential,
        resources,
        counters,
        Some(&run.context()),
    );
    assert!(obs.failed_lanes.is_empty());
    let snapshot = run.snapshot();
    assert_eq!(snapshot.work_count(W::ContentBytes), 216_384);
    assert_eq!(snapshot.work_count(W::ContentReads), 9);
    assert_eq!(snapshot.work_count(W::ContentSampleHits), 1);
    assert_eq!(snapshot.work_count(W::ContentPrefixRereads), 0);
    assert_eq!(snapshot.work_count(W::ContentSampleRejects), 1);
    assert_eq!(snapshot.work_count(W::ContentFullReached), 1);
    assert_eq!(snapshot.work_count(W::IdleDescriptorsPeak), 1);
    assert!(snapshot.work_count(W::IdleScratchBytesPeak) <= 1024 * 1024);
    assert_eq!(snapshot.work_count(W::FiemapPages), 0);
    assert!(snapshot.validity.valid);
    assert!(snapshot.arithmetic_failures().is_empty());
    assert_eq!(snapshot.class("compare.content_sample").unwrap().count, 2);
    assert_eq!(snapshot.class("compare.content_full").unwrap().count, 1);
}

#[test]
fn full_only_peer_resumes_a_sampled_source_continuation() {
    let f = Fixture::new();
    f.both_file("entry", &vec![3; 100_000]);
    let second = f.root.join("second");
    std::fs::create_dir(&second).unwrap();
    file(&second.join("entry"), &vec![3; 100_000]);
    file(&f.target.join("entry"), &vec![4; 100_000]);
    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);
    let policy = RecipePolicy::by_lane(vec![
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash),
    ]);
    let obs = observe_multi(
        &f.original,
        &[f.target.as_path(), second.as_path()],
        &policy,
        &DirectoryInput::Physical,
        Execution::Sequential,
        Arc::clone(&resources),
        &count,
    );
    assert!(obs.failed_lanes.is_empty());
    assert_eq!(
        obs.group.lane(0).unwrap().entry(0).comparison,
        Comparison::Different
    );
    assert_eq!(
        obs.group.lane(1).unwrap().entry(0).comparison,
        Comparison::Equal
    );
    assert_eq!(count.bytes(&f.original.join("entry")), 100_000);
}

#[cfg(feature = "parallel")]
#[test]
fn wide_parallel_lanes_keep_contextual_recipes_and_compact_evidence_isolated() {
    let f = Fixture::new();
    for i in 0..96 {
        f.both_file(format!("file-{i:03}"), &vec![i as u8; 1024]);
    }
    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);
    let policy = RecipePolicy::by_entry(|_lane, name| {
        let idx: usize = name
            .to_str()
            .unwrap()
            .trim_start_matches("file-")
            .parse()
            .unwrap();
        Some(if idx % 2 == 0 {
            ComparisonRecipe::stat(StatChecks::SIZE)
        } else {
            ComparisonRecipe::content_hash()
        })
    });
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    for execution in [Execution::Sequential, Execution::Parallel] {
        let obs = pool.install(|| {
            observe_multi(
                &f.original,
                &[f.target.as_path(), f.target.as_path()],
                &policy,
                &DirectoryInput::Physical,
                execution,
                Arc::clone(&resources),
                &count,
            )
        });
        assert!(obs.failed_lanes.is_empty());
        for lane_id in 0..2 {
            let lane = obs.group.lane(lane_id).unwrap();
            assert_eq!(lane.len(), 96);
            assert_eq!(lane.observed_recipe(), ObservedRecipe::Mixed);
            for i in 0..96 {
                let entry = lane.entry(i);
                assert_eq!(entry.comparison, Comparison::Equal);
                assert_eq!(
                    entry
                        .source
                        .observed()
                        .unwrap()
                        .unwrap()
                        .comparison
                        .is_present(),
                    i % 2 != 0
                );
            }
        }
    }
    let uniform = RecipePolicy::fixed(ComparisonRecipe::stat(StatChecks::SIZE));
    for execution in [Execution::Sequential, Execution::Parallel] {
        let obs = pool.install(|| {
            observe_multi(
                &f.original,
                &[f.target.as_path()],
                &uniform,
                &DirectoryInput::Physical,
                execution,
                Arc::clone(&resources),
                &count,
            )
        });
        assert!(obs.failed_lanes.is_empty());
        let lane = obs.group.lane(0).unwrap();
        assert_eq!(lane.len(), 96);
        assert_eq!(
            lane.observed_recipe(),
            ObservedRecipe::Single(ComparisonRecipe::stat(StatChecks::SIZE))
        );
    }
    for i in 0..96 {
        assert_eq!(
            count.bytes(&f.original.join(format!("file-{i:03}"))),
            if i % 2 == 0 { 0 } else { 2048 }
        );
    }
}

/// Explicit existing Btrfs scratch root; no mounts, privilege escalation or
/// fallback copies. Missing opt-in is a capability skip, not backend evidence.
#[cfg(target_os = "linux")]
#[test]
fn live_btrfs_cross_subvolume_reflinks_independent_maps_inline_and_compression() {
    let Some(root) = std::env::var_os("DIFF_DIRS_BTRFS_TEST_ROOT") else {
        eprintln!(
            "SKIP live Btrfs: set DIFF_DIRS_BTRFS_TEST_ROOT to an owned existing Btrfs directory"
        );
        return;
    };
    let target_root =
        std::env::var_os("DIFF_DIRS_BTRFS_TARGET_ROOT").unwrap_or_else(|| root.clone());
    let source_fixture = Fixture::new_in(Path::new(&root));
    let target_fixture = Fixture::new_in(Path::new(&target_root));
    let (s, t) = (&source_fixture.original, &target_fixture.target);
    let mut state = 123_456_789_u64;
    let bytes: Vec<u8> = (0..262_144)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    file(&s.join("reflink"), &bytes);
    std::fs::File::open(s.join("reflink"))
        .unwrap()
        .sync_all()
        .unwrap();
    let out = std::process::Command::new("cp")
        .arg("--reflink=always")
        .arg(s.join("reflink"))
        .arg(t.join("reflink"))
        .output()
        .unwrap();
    assert!(out.status.success(), "required reflink: {:?}", out);
    for root in [s, t] {
        file(&root.join("independent"), &bytes);
        file(&root.join("inline"), b"tiny");
        std::fs::File::create(root.join("holes"))
            .unwrap()
            .set_len(200_000)
            .unwrap();
    }
    let resources = Arc::new(ObservationResources::default());
    let count = Count::new(&resources);
    let mut source_digests = Vec::new();
    for check in [
        LayoutCheck::SampledHash(SampleBytes::KIB16),
        LayoutCheck::FullHash,
        LayoutCheck::Direct,
    ] {
        let recipe = ComparisonRecipe::layout_hash().with_layout(check);
        let obs = observe_single(
            s,
            t,
            &RecipePolicy::fixed(recipe),
            &DirectoryInput::Physical,
            Arc::clone(&resources),
            &count,
        );
        assert!(obs.failed_lanes.is_empty());
        let lane = obs.group.lane(0).unwrap();
        for e in lane.entries() {
            match e.name.to_str().unwrap() {
                "reflink" | "holes" => {
                    assert_eq!(e.comparison, Comparison::Equal, "{:?} {:?}", check, e.name)
                }
                "independent" => assert_eq!(e.comparison, Comparison::Different, "{:?}", check),
                "inline" => {
                    if e.comparison == Comparison::Different {
                        eprintln!(
                            "SKIP inline unsupported check: fixture was allocated as linear extents"
                        );
                    } else {
                        assert_eq!(
                            e.comparison,
                            Comparison::Unsupported {
                                code: UNSUPPORTED_MAPPING
                            }
                        );
                    }
                }
                other => panic!("unexpected entry {other}"),
            }
            if e.name == "reflink" {
                let sf = e
                    .source
                    .observed()
                    .unwrap()
                    .unwrap()
                    .comparison
                    .present()
                    .unwrap();
                let tf = e.target.unwrap().comparison.present().unwrap();
                assert_eq!(sf.layout_domain, tf.layout_domain);
                if std::env::var_os("DIFF_DIRS_BTRFS_TARGET_ROOT").is_some() {
                    assert_ne!(
                        sf.layout_binding.unwrap().subvolume,
                        tf.layout_binding.unwrap().subvolume
                    );
                }
                if check != LayoutCheck::Direct {
                    source_digests.push(sf.layout_full.clone());
                }
            }
        }
    }
    assert_eq!(source_digests[0], source_digests[1]);

    let out = std::process::Command::new("btrfs")
        .args(["property", "set"])
        .arg(s)
        .args(["compression", "zstd"])
        .output()
        .unwrap();
    if out.status.success() {
        file(&s.join("compressed"), &vec![b'z'; 1024 * 1024]);
        std::fs::File::open(s.join("compressed"))
            .unwrap()
            .sync_all()
            .unwrap();
        let out = std::process::Command::new("cp")
            .arg("--reflink=always")
            .arg(s.join("compressed"))
            .arg(t.join("compressed"))
            .output()
            .unwrap();
        assert!(out.status.success());
        let fresh_res = Arc::new(ObservationResources::default());
        let fresh_count = Count::new(&fresh_res);
        let obs = observe_single(
            s,
            t,
            &RecipePolicy::fixed(ComparisonRecipe::layout_hash()),
            &DirectoryInput::Physical,
            Arc::clone(&fresh_res),
            &fresh_count,
        );
        let lane = obs.group.lane(0).unwrap();
        let e = lane.entries().find(|e| e.name == "compressed").unwrap();
        assert_eq!(
            e.comparison,
            Comparison::Unsupported {
                code: UNSUPPORTED_MAPPING
            }
        );
    } else {
        eprintln!("SKIP compressed fixture: {:?}", out);
    }
}
