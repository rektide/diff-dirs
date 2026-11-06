use crate::acquire::{Acquire, Physical};
use crate::test_support::{Fixture, file};
use crate::*;
use std::path::{Path, PathBuf};
#[cfg(feature = "file-comparison")]
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

struct PolicyFor {
    recipe: Option<ComparisonRecipe>,
    omit: bool,
    legacy: bool,
}
impl Policy for PolicyFor {
    type Context = ();
    fn identity(&self) -> &SemanticId {
        Mirror.identity()
    }
    fn initial_context(&self) {}
    fn observation_profile(&self) -> ObservationProfile {
        if self.legacy {
            ObservationProfile::LegacyFull
        } else {
            ObservationProfile::Staged
        }
    }
    fn shape(&self, _: &(), choices: &mut ShapeChoices<'_, ()>) -> Result<(), CheckError> {
        for mut e in choices.entries_mut() {
            if let Some(r) = self.recipe {
                e.set_comparison(r);
            }
            if self.omit {
                e.preserve_tree();
            }
        }
        Ok(())
    }
    fn select(&self, _: &(), choices: &mut Choices<'_, ()>) -> Result<(), CheckError> {
        for mut e in choices.entries_mut() {
            assert!(e.facts().source.is_none_or(|s| matches!(s.comparison, Available::NotRequested)));
            assert!(matches!(e.facts().terminal_comparison, Available::NotRequested));
            if matches!(e.comparison(), Comparison::Unsupported { .. } | Comparison::Unresolved { .. }) {
                e.preserve_tree();
            }
        }
        Ok(())
    }
}
fn policy() -> PolicyFor {
    PolicyFor {
        recipe: None,
        omit: false,
        legacy: false,
    }
}
pub(crate) fn assert_recipe_parity(p: &PreparedDirectory<()>) {
    for (i, e) in p.selection().entries().enumerate() {
        if let Some(recipe) = e.comparison_recipe.filter(|_| e.comparison != Comparison::NotAssessed) {
            let pure = RecipeComparator::new(recipe)
                .compare(ComparisonInput {
                    shape: e.shape(),
                    facts: p.facts(SlotId(i)),
                    source_path: &p.source_root().join(e.name()),
                    target_path: &p.target_root().join(e.name()),
                })
                .unwrap();
            assert_eq!(pure, e.comparison, "{recipe:?} {:?}", e.name());
        }
    }
}
pub(crate) fn heavy_recipes() -> [ComparisonRecipe; 7] {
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
#[cfg_attr(not(feature = "file-comparison"), allow(dead_code))]
pub(crate) struct Count<'a> {
    physical: Physical<'a>,
    pub(crate) opens: AtomicUsize,
    reads: Mutex<Vec<(PathBuf, u64, usize)>>,
    pub(crate) pages: AtomicUsize,
    pub(crate) lists: AtomicUsize,
    mock_layout: bool,
    fail_open: Option<PathBuf>,
    short_reads: bool,
    extra_eof: Option<(PathBuf, usize)>,
    fail_eof: Option<PathBuf>,
    #[cfg(feature = "file-comparison")]
    fault: Option<(PathBuf, TerminalFault)>,
    #[cfg(feature = "file-comparison")]
    bindings: Mutex<Vec<PathBuf>>,
}
#[cfg(feature = "file-comparison")]
#[derive(Clone, Copy, Debug)]
pub(crate) enum TerminalFault {
    OpenUnsupported,
    OpenChanged,
    BindingUnsupported,
    BindingUnresolved,
    Domain,
    BindingChangedOnReuse,
    VerifyChanged,
    FinalNameAbsent,
}
impl<'a> Count<'a> {
    pub(crate) fn new(resources: &'a ObservationResources) -> Self {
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
            #[cfg(feature = "file-comparison")]
            fault: None,
            #[cfg(feature = "file-comparison")]
            bindings: Mutex::new(Vec::new()),
        }
    }
    #[cfg(feature = "file-comparison")]
    pub(crate) fn bytes(&self, path: &Path) -> usize {
        self.reads.lock().unwrap().iter().filter(|(p, _, _)| p == path).map(|(_, _, n)| n).sum()
    }
    #[cfg(feature = "file-comparison")]
    pub(crate) fn extra_eof(&mut self, path: PathBuf, after: usize) {
        self.extra_eof = Some((path, after));
    }
    #[cfg(feature = "file-comparison")]
    pub(crate) fn fault(&mut self, path: PathBuf, fault: TerminalFault) {
        self.fault = Some((path, fault));
        self.mock_layout = true;
    }
    #[cfg(feature = "file-comparison")]
    fn fault_at(&self, path: &Path) -> Option<TerminalFault> {
        self.fault.as_ref().filter(|(p, _)| p == path).map(|(_, f)| *f)
    }
}
impl Acquire for Count<'_> {
    fn list(&self, p: &Path) -> Result<Vec<diff_dirs_tree_observe::Entry>, Error> {
        self.lists.fetch_add(1, Ordering::Relaxed);
        self.physical.list(p)
    }
    fn metadata(&self, e: diff_dirs_tree_observe::Entry) -> Result<std::fs::Metadata, Error> {
        self.physical.metadata(e)
    }
    fn root_metadata(&self, p: &Path) -> Result<std::fs::Metadata, Error> {
        self.physical.root_metadata(p)
    }
    fn path_metadata(&self, p: &Path) -> Result<std::fs::Metadata, Error> {
        #[cfg(feature = "file-comparison")]
        if matches!(self.fault_at(p), Some(TerminalFault::FinalNameAbsent)) && self.opens.load(Ordering::Relaxed) != 0 {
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
    #[cfg(feature = "file-comparison")]
    fn open_regular(&self, p: &Path, m: &std::fs::Metadata) -> Result<Observed<diff_dirs_tree_observe::file::RegularFile>, Error> {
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
                std::io::Error::new(std::io::ErrorKind::PermissionDenied, "original denied cause"),
            ));
        }
        self.physical.open_regular(p, m)
    }
    #[cfg(feature = "file-comparison")]
    fn verify_regular(&self, f: &diff_dirs_tree_observe::file::RegularFile) -> Result<Observed<()>, Error> {
        if matches!(self.fault_at(f.path()), Some(TerminalFault::VerifyChanged)) {
            return Ok(Observed::Unresolved(905));
        }
        self.physical.verify_regular(f)
    }
    #[cfg(feature = "file-comparison")]
    fn read_at(&self, f: &diff_dirs_tree_observe::file::RegularFile, b: &mut [u8], at: u64) -> Result<usize, Error> {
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
                && reads.iter().filter(|(p, offset, _)| p == path && *offset == at).count() >= *after
            {
                b[0] = 0x7f;
                reads.push((f.path().to_owned(), at, 1));
                return Ok(1);
            }
        }
        let n = if self.short_reads { b.len().min(613) } else { b.len() };
        let got = self.physical.read_at(f, &mut b[..n], at)?;
        self.reads.lock().unwrap().push((f.path().to_owned(), at, got));
        Ok(got)
    }
    #[cfg(feature = "file-comparison")]
    fn layout_binding(&self, f: &diff_dirs_tree_observe::file::RegularFile) -> Result<Observed<diff_dirs_tree_observe::layout::LayoutBinding>, Error> {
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
        Ok(Observed::Ready(diff_dirs_tree_observe::layout::LayoutBinding {
            domain: LayoutDomain {
                unique_mount: if matches!(self.fault_at(f.path()), Some(TerminalFault::Domain))
                    || (f.path().file_name().unwrap() == "foreign" && f.path().to_string_lossy().contains("target"))
                {
                    43
                } else {
                    42
                },
                filesystem: [7; 16],
            },
            subvolume: if matches!(self.fault_at(f.path()), Some(TerminalFault::BindingChangedOnReuse)) && reuse {
                3
            } else if f.path().to_string_lossy().contains("target") {
                2
            } else {
                1
            },
            inode: f.stamp().inode,
        }))
    }
    #[cfg(feature = "file-comparison")]
    fn fiemap_page(
        &self,
        f: &diff_dirs_tree_observe::file::RegularFile,
        start: u64,
        end: u64,
    ) -> Result<Observed<diff_dirs_tree_observe::layout::LayoutPage>, Error> {
        self.pages.fetch_add(1, Ordering::Relaxed);
        if !self.mock_layout {
            return self.physical.fiemap_page(f, start, end);
        }
        use diff_dirs_tree_observe::layout::{LayoutPage, RawExtent};
        let len = f.stamp().len;
        if f.path().file_name().unwrap() == "fragmented" {
            return Ok(Observed::Ready(LayoutPage {
                extents: (start..end.min(start + 256))
                    .map(|logical| RawExtent::new(logical, 1000000 + logical * 2, 1, 0))
                    .collect(),
            }));
        }
        let early = f.path().file_name().unwrap() == "early" && f.path().to_string_lossy().contains("target");
        let late = f.path().file_name().unwrap() == "late" && f.path().to_string_lossy().contains("target");
        let split = 65536.min(len);
        let records = if late {
            vec![RawExtent::new(0, 1000000, split, 0), RawExtent::new(split, 2000000, len - split, 1)]
        } else {
            vec![RawExtent::new(
                0,
                if early { 3000000 } else { 1000000 },
                len,
                if f.path().file_name().unwrap() == "encoded" { 8 } else { 1 | 0x2000 },
            )]
        };
        Ok(Observed::Ready(LayoutPage {
            extents: records.into_iter().filter(|e| e.logical + e.length > start && e.logical < end).collect(),
        }))
    }
}

#[cfg(feature = "file-comparison")]
#[test]
fn foreign_domains_unsupported_extents_and_direct_map_limits_never_advance_to_contents() {
    let f = Fixture::new();
    for name in ["foreign", "encoded", "fragmented"] {
        f.both_file(name, &vec![3; 5000]);
    }
    let source = SourceSession::new(&f.original);
    let mut count = Count::new(source.resources());
    count.mock_layout = true;
    let out = inspect(
        &source,
        &f.target,
        &f.target,
        &policy(),
        &RecipeComparator::new(ComparisonRecipe::direct_layout().with_content(ContentCheck::FullHash)),
        &count,
    );
    let selection = out[0].outcome.as_ref().unwrap().selection();
    for e in selection.entries() {
        let code = match e.name().to_str().unwrap() {
            "foreign" => diff_dirs_tree_observe::file::ADDRESS_DOMAIN,
            "encoded" => diff_dirs_tree_observe::file::UNSUPPORTED_MAPPING,
            "fragmented" => diff_dirs_tree_observe::file::OBSERVATION_LIMIT,
            _ => unreachable!(),
        };
        assert_eq!(
            e.comparison,
            if e.name() == "fragmented" {
                Comparison::Unresolved { code }
            } else {
                Comparison::Unsupported { code }
            }
        );
    }
    assert!(count.reads.lock().unwrap().is_empty());
}
fn inspect<M: Comparator>(
    source: &SourceSession,
    target: &Path,
    physical: &Path,
    p: &PolicyFor,
    c: &M,
    count: &impl Acquire,
) -> Vec<TargetComparison<PreparedDirectory<()>>> {
    let out = crate::visitor::shared::inspect_group_using(
        source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(source.root()),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        },
        &[TargetInspection {
            target: 0,
            logical_root: target,
            physical_directory: Some(physical),
            context: &(),
            policy: p,
            comparator: c,
        }],
        &NoExecutionDemand,
        Execution::Sequential,
        count,
        None,
    )
    .unwrap();
    for p in out.iter().filter_map(|o| o.outcome.as_ref().ok()) {
        assert_recipe_parity(p);
    }
    out
}
#[test]
fn recipe_identity_is_strict_and_configurable() {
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
    let f = Fixture::new();
    f.both_file("entry", b"same");
    let source = SourceSession::new(&f.original);
    let count = Count::new(source.resources());
    let stat = ComparisonRecipe::stat(StatChecks::SIZE);
    let out = inspect(&source, &f.target, &f.target, &policy(), &RecipeComparator::new(stat), &count);
    let p = out[0].outcome.as_ref().unwrap();
    let e = p.selection().entry(SlotId(0));
    let recipe = ComparisonRecipe::content_hash();
    let make = |facts| ComparisonInput {
        shape: e.shape(),
        facts,
        source_path: source.root(),
        target_path: &f.target,
    };
    // No terminal or file evidence: the pure evaluator must not infer equality.
    assert!(RecipeComparator::new(recipe).compare(make(p.facts(SlotId(0)))).is_err());
    let terminal = RecipeTerminal::new(recipe, Comparison::Unsupported { code: 901 }).unwrap();
    let mut facts = p.facts(SlotId(0));
    facts.terminal_comparison = Available::Known(&terminal);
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
    stat_facts.terminal_comparison = Available::Known(&stat_terminal);
    assert!(RecipeComparator::new(stat).compare(make(stat_facts)).is_err());
    assert!(RecipeTerminal::new(recipe, Comparison::Equal).is_none());
    assert!(RecipeTerminal::new(recipe, Comparison::Different).is_none());
    assert!(RecipeTerminal::new(recipe, Comparison::NotAssessed).is_none());
    let different = f.root.join("different");
    file(&different, b"different length");
    let metadata = std::fs::symlink_metadata(different).unwrap();
    facts.target.as_mut().unwrap().attributes = Available::Known(&metadata);
    assert!(RecipeComparator::new(recipe).compare(make(facts)).is_err());
}

#[cfg(not(feature = "file-comparison"))]
#[test]
fn disabled_backend_terminal_evidence_replays_all_recipes() {
    let f = Fixture::new();
    f.both_file("entry", b"same");
    for recipe in heavy_recipes() {
        let source = SourceSession::new(&f.original);
        let count = Count::new(source.resources());
        let out = inspect(&source, &f.target, &f.target, &policy(), &RecipeComparator::new(recipe), &count);
        let p = out[0].outcome.as_ref().unwrap();
        assert_recipe_parity(p);
        assert_eq!(
            p.facts(SlotId(0)).terminal_comparison.known().unwrap().comparison(),
            Comparison::Unsupported {
                code: diff_dirs_tree_observe::file::BACKEND_UNAVAILABLE
            }
        );
        assert!(matches!(p.facts(SlotId(0)).source.unwrap().comparison, Available::NotRequested));
        assert_eq!(count.opens.load(Ordering::Relaxed), 0);
    }
}

#[cfg(feature = "file-comparison")]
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
                f.both_file("entry", &vec![7; 100000]);
                let source = SourceSession::new(&f.original);
                let mut count = Count::new(source.resources());
                count.fault(if target_side { f.target.join("entry") } else { f.original.join("entry") }, fault);
                let comparators = [RecipeComparator::new(recipe), RecipeComparator::new(ComparisonRecipe::stat(StatChecks::SIZE))];
                let p = policy();
                let lanes: Vec<_> = comparators
                    .iter()
                    .enumerate()
                    .map(|(target, comparator)| TargetInspection {
                        target,
                        logical_root: &f.target,
                        physical_directory: Some(&f.target),
                        context: &(),
                        policy: &p,
                        comparator,
                    })
                    .collect();
                let out = crate::visitor::shared::inspect_group_using(
                    &source,
                    DirectoryRequest {
                        relative: Path::new(""),
                        source_directory: Some(&f.original),
                        purpose: Purpose::Compare,
                        admission: DirectoryAdmission::AlreadyAdmitted,
                    },
                    &lanes,
                    &ComparisonEnrichment,
                    Execution::Sequential,
                    &count,
                    None,
                )
                .unwrap();
                let p = out[0].outcome.as_ref().unwrap();
                assert_recipe_parity(p);
                let expected = fault.expected(recipe);
                assert_eq!(p.selection().entry(SlotId(0)).comparison, expected, "{recipe:?} {fault:?} {target_side}");
                assert_eq!(p.facts(SlotId(0)).terminal_comparison.known().is_some(), expected != Comparison::Equal);
                let peer = out[1].outcome.as_ref().unwrap();
                assert_recipe_parity(peer);
                assert_eq!(peer.selection().entry(SlotId(0)).comparison, Comparison::Equal);
                assert!(matches!(peer.facts(SlotId(0)).terminal_comparison, Available::NotRequested));
                assert!(matches!(peer.facts(SlotId(0)).source.unwrap().comparison, Available::NotRequested));
                match fault {
                    TerminalFault::OpenUnsupported | TerminalFault::OpenChanged => {
                        assert_eq!(count.opens.load(Ordering::Relaxed), if target_side { 2 } else { 1 });
                        assert!(count.reads.lock().unwrap().is_empty());
                        assert_eq!(count.pages.load(Ordering::Relaxed), 0);
                    }
                    TerminalFault::BindingUnsupported | TerminalFault::BindingUnresolved | TerminalFault::Domain if recipe.layout().is_some() => {
                        assert_eq!(count.pages.load(Ordering::Relaxed), 0);
                        assert!(count.reads.lock().unwrap().is_empty());
                        assert_eq!(
                            count.bindings.lock().unwrap().len(),
                            if target_side || matches!(fault, TerminalFault::Domain) { 2 } else { 1 }
                        );
                    }
                    _ => (),
                }
            }
        }
    }
}

pub(crate) struct ComparisonEnrichment;
impl ExecutionDemand for ComparisonEnrichment {
    fn for_entry<C>(&self, _: EntrySelectionRef<'_, C>) -> SideDemands {
        SideDemands {
            source: Demand::FULL,
            target: Demand::FULL,
        }
    }
}

#[cfg(feature = "file-comparison")]
impl TerminalFault {
    pub(crate) fn expected(self, recipe: ComparisonRecipe) -> Comparison {
        match self {
            Self::OpenUnsupported => Comparison::Unsupported { code: 901 },
            Self::OpenChanged => Comparison::Unresolved { code: 902 },
            Self::BindingUnsupported if recipe.layout().is_some() => Comparison::Unsupported { code: 903 },
            Self::BindingUnresolved if recipe.layout().is_some() => Comparison::Unresolved { code: 904 },
            Self::Domain if recipe.layout().is_some() => Comparison::Unsupported {
                code: diff_dirs_tree_observe::file::ADDRESS_DOMAIN,
            },
            Self::VerifyChanged => Comparison::Unresolved { code: 905 },
            Self::FinalNameAbsent | Self::BindingChangedOnReuse => Comparison::Unresolved {
                code: diff_dirs_tree_observe::file::OBSERVED_CHANGE,
            },
            _ => Comparison::Equal,
        }
    }
}

#[cfg(feature = "file-comparison")]
#[test]
fn changed_source_layout_binding_refuses_cached_evidence_and_replays_the_reason() {
    let f = Fixture::new();
    f.both_file("entry", &vec![7; 100000]);
    for recipe in [
        ComparisonRecipe::layout_hash(),
        ComparisonRecipe::layout_hash().with_layout(LayoutCheck::FullHash),
        ComparisonRecipe::direct_layout(),
    ] {
        let source = SourceSession::new(&f.original);
        let mut count = Count::new(source.resources());
        count.fault(f.original.join("entry"), TerminalFault::BindingChangedOnReuse);
        let c = RecipeComparator::new(recipe);
        let p = policy();
        let lanes: Vec<_> = (0..2)
            .map(|target| TargetInspection {
                target,
                logical_root: &f.target,
                physical_directory: Some(&f.target),
                context: &(),
                policy: &p,
                comparator: &c,
            })
            .collect();
        let out = crate::visitor::shared::inspect_group_using(
            &source,
            DirectoryRequest {
                relative: Path::new(""),
                source_directory: Some(&f.original),
                purpose: Purpose::Compare,
                admission: DirectoryAdmission::AlreadyAdmitted,
            },
            &lanes,
            &ComparisonEnrichment,
            Execution::Sequential,
            &count,
            None,
        )
        .unwrap();
        for o in &out {
            assert_recipe_parity(o.outcome.as_ref().unwrap());
        }
        assert_eq!(out[0].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison, Comparison::Equal);
        assert_eq!(
            out[1].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison,
            TerminalFault::BindingChangedOnReuse.expected(recipe)
        );
        assert_eq!(count.pages.load(Ordering::Relaxed), 2);
        assert_eq!(count.bindings.lock().unwrap().len(), 3);
    }
}

#[test]
fn names_preserved_leaf_root_never_runs_a_recipe_or_reopens_in_shape() {
    struct Preserve;
    impl Policy for Preserve {
        type Context = ();
        fn identity(&self) -> &SemanticId {
            Mirror.identity()
        }
        fn initial_context(&self) {}
        fn names(&self, _: &(), names: &mut Names) -> Result<(), CheckError> {
            for name in names.entries_mut() {
                name.preserve_tree();
            }
            Ok(())
        }
        fn shape(&self, _: &(), choices: &mut ShapeChoices<'_, ()>) -> Result<(), CheckError> {
            for mut e in choices.entries_mut() {
                e.set_comparison(ComparisonRecipe::content_hash());
                e.request(SideDemands {
                    source: Demand::FULL,
                    target: Demand::FULL,
                });
                e.set_action(Action::InstallLeaf);
            }
            Ok(())
        }
    }
    let f = Fixture::new();
    f.both_file("leaf", b"same");
    let source_path = f.original.join("leaf");
    let target = f.target.join("leaf");
    let source = SourceSession::new(&source_path);
    let count = Count::new(source.resources());
    let c = RecipeComparator::new(ComparisonRecipe::content_hash());
    let out = crate::visitor::shared::inspect_group_using(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&source_path),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::RootGated,
        },
        &[TargetInspection {
            target: 0,
            logical_root: &target,
            physical_directory: Some(&target),
            context: &(),
            policy: &Preserve,
            comparator: &c,
        }],
        &NoExecutionDemand,
        Execution::Sequential,
        &count,
        None,
    )
    .unwrap();
    let p = out[0].outcome.as_ref().unwrap();
    assert_eq!(p.selection().entry(SlotId(0)).action, Action::PreserveTree);
    assert_eq!(p.selection().entry(SlotId(0)).comparison, Comparison::NotAssessed);
    assert_eq!(count.opens.load(Ordering::Relaxed), 0);
    assert_eq!(count.pages.load(Ordering::Relaxed), 0);
}
#[test]
fn stat_omitted_size_rejected_structural_and_legacy_override_open_nothing() {
    let f = Fixture::new();
    f.both_file("file", b"same");
    let source = SourceSession::new(&f.original);
    let count = Count::new(source.resources());
    assert!(inspect(&source, &f.target, &f.target, &policy(), &StatKey, &count)[0].outcome.is_ok());
    let omit = PolicyFor { omit: true, ..policy() };
    assert!(
        inspect(
            &source,
            &f.target,
            &f.target,
            &omit,
            &RecipeComparator::new(ComparisonRecipe::content_hash()),
            &count
        )[0]
        .outcome
        .is_ok()
    );
    file(&f.target.join("file"), b"larger");
    let result = inspect(
        &source,
        &f.target,
        &f.target,
        &policy(),
        &RecipeComparator::new(ComparisonRecipe::content_hash()),
        &count,
    );
    assert_eq!(
        result[0].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison,
        Comparison::Different
    );
    std::fs::remove_file(f.target.join("file")).unwrap();
    std::fs::create_dir(f.target.join("file")).unwrap();
    let result = inspect(
        &source,
        &f.target,
        &f.target,
        &policy(),
        &RecipeComparator::new(ComparisonRecipe::content_hash()),
        &count,
    );
    assert_eq!(
        result[0].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison,
        Comparison::Different
    );
    let legacy = PolicyFor {
        legacy: true,
        recipe: Some(ComparisonRecipe::content_hash()),
        ..policy()
    };
    assert!(inspect(&source, &f.target, &f.target, &legacy, &StatKey, &count)[0].outcome.is_err());
    assert_eq!(count.opens.load(Ordering::Relaxed), 0);
    assert!(count.reads.lock().unwrap().is_empty());
    assert_eq!(count.pages.load(Ordering::Relaxed), 0);
}
#[cfg(not(feature = "file-comparison"))]
#[test]
fn disabled_backend_is_explicit_not_equal() {
    let f = Fixture::new();
    f.both_file("file", b"same");
    let s = SourceSession::new(&f.original);
    let count = Count::new(s.resources());
    let out = inspect(
        &s,
        &f.target,
        &f.target,
        &policy(),
        &RecipeComparator::new(ComparisonRecipe::content_hash()),
        &count,
    );
    assert_eq!(
        out[0].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison,
        Comparison::Unsupported {
            code: diff_dirs_tree_observe::file::BACKEND_UNAVAILABLE
        }
    );
}
#[cfg(unix)]
#[test]
fn heavy_recipes_keep_literal_symlinks_without_opening_referents() {
    let f = Fixture::new();
    std::os::unix::fs::symlink("missing-one", f.original.join("link")).unwrap();
    std::os::unix::fs::symlink("missing-two", f.target.join("link")).unwrap();
    let source = SourceSession::new(&f.original);
    let count = Count::new(source.resources());
    let out = inspect(
        &source,
        &f.target,
        &f.target,
        &policy(),
        &RecipeComparator::new(ComparisonRecipe::layout_hash().with_content(ContentCheck::FullHash)),
        &count,
    );
    assert_eq!(out[0].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison, Comparison::Different);
    assert_eq!(count.opens.load(Ordering::Relaxed), 0);
    assert_eq!(count.pages.load(Ordering::Relaxed), 0);
}
#[cfg(feature = "file-comparison")]
#[test]
fn contents_samples_full_and_exact_early_late_equal_short_empty_sparse() {
    use xxhash_rust::xxh3::xxh3_128;
    for prefix in [SampleBytes::KIB16, SampleBytes::KIB32] {
        let f = Fixture::new();
        for (name, len) in [
            ("early", 150000),
            ("late", 150000),
            ("equal", 150000),
            ("short", 7),
            ("empty", 0),
            ("sparse", 150000),
        ] {
            if name == "sparse" {
                for path in [f.original.join(name), f.target.join(name)] {
                    std::fs::File::create(path).unwrap().set_len(len as u64).unwrap();
                }
            } else {
                f.both_file(name, &vec![17; len]);
            }
        }
        for (name, at) in [("early", 0), ("late", 149999)] {
            let mut b = std::fs::read(f.target.join(name)).unwrap();
            b[at] ^= 1;
            file(&f.target.join(name), &b);
        }
        let source = SourceSession::new(&f.original);
        let mut count = Count::new(source.resources());
        count.short_reads = true;
        let recipe = ComparisonRecipe::content_hash().with_content(ContentCheck::SampledHash(prefix));
        let outcomes = inspect(&source, &f.target, &f.target, &policy(), &RecipeComparator::new(recipe), &count);
        let prepared = outcomes[0].outcome.as_ref().unwrap();
        for (i, e) in prepared.selection().entries().enumerate() {
            let mismatch = e.name() == "early" || e.name() == "late";
            assert_eq!(e.comparison, if mismatch { Comparison::Different } else { Comparison::Equal });
            assert_eq!(e.comparison_recipe, Some(recipe));
            let sf = prepared.facts(SlotId(i)).source.unwrap().comparison.known().unwrap();
            if e.name() == "early" {
                assert!(sf.content_full.is_none());
                assert_eq!(count.bytes(&f.target.join("early")), prefix.get() as usize);
            } else {
                let Observed::Ready(full) = sf.content_full.as_ref().unwrap() else {
                    panic!("full supported");
                };
                assert_eq!(full.xxh3_128, xxh3_128(&std::fs::read(f.original.join(e.name())).unwrap()));
            }
        }
        assert_eq!(count.pages.load(Ordering::Relaxed), 0);
        for check in [ContentCheck::FullHash, ContentCheck::ExactBytes] {
            let out = inspect(
                &source,
                &f.target,
                &f.target,
                &policy(),
                &RecipeComparator::new(recipe.with_content(check)),
                &count,
            );
            assert_eq!(out[0].outcome.as_ref().unwrap().selection().coverage().different, 2);
        }
    }
}
#[cfg(feature = "file-comparison")]
#[test]
fn actual_eof_is_required_for_empty_short_full_and_exact_contents() {
    use diff_dirs_tree_observe::file::OBSERVED_CHANGE;
    let f = Fixture::new();
    for (name, len) in [("empty", 0), ("short", 7), ("long", 100000)] {
        f.both_file(name, &vec![7; len]);
    }
    for check in [ContentCheck::SampledHash(SampleBytes::KIB16), ContentCheck::FullHash, ContentCheck::ExactBytes] {
        for name in ["empty", "short", "long"] {
            for root in [&f.original, &f.target] {
                let source = SourceSession::new(&f.original);
                let mut count = Count::new(source.resources());
                count.extra_eof(root.join(name), 0);
                let c = RecipeComparator::new(ComparisonRecipe::content_hash().with_content(check));
                let out = inspect(&source, &f.target, &f.target, &policy(), &c, &count);
                for e in out[0].outcome.as_ref().unwrap().selection().entries() {
                    assert_eq!(
                        e.comparison,
                        if e.name() == name {
                            Comparison::Unresolved { code: OBSERVED_CHANGE }
                        } else {
                            Comparison::Equal
                        },
                        "{check:?} {root:?} {name}"
                    );
                }
            }
        }
    }
    let source = SourceSession::new(&f.original);
    let mut count = Count::new(source.resources());
    count.fail_eof = Some(f.original.join("empty"));
    let out = inspect(
        &source,
        &f.target,
        &f.target,
        &policy(),
        &RecipeComparator::new(ComparisonRecipe::exact_bytes()),
        &count,
    );
    assert!(
        matches!(out[0].outcome.as_ref().unwrap_err().as_ref(), Error::Io { operation: "injected EOF read", source, .. } if source.kind() == std::io::ErrorKind::PermissionDenied && source.to_string() == "original EOF cause")
    );
}

#[cfg(feature = "file-comparison")]
#[test]
fn reused_complete_source_proof_rechecks_eof_without_rereading_contents() {
    let f = Fixture::new();
    f.both_file("entry", &vec![7; 100000]);
    let second = f.root.join("second");
    std::fs::create_dir(&second).unwrap();
    file(&second.join("entry"), &vec![7; 100000]);
    for check in [ContentCheck::SampledHash(SampleBytes::KIB16), ContentCheck::FullHash] {
        let source = SourceSession::new(&f.original);
        let mut count = Count::new(source.resources());
        count.extra_eof(f.original.join("entry"), 1);
        let c = RecipeComparator::new(ComparisonRecipe::content_hash().with_content(check));
        let p = policy();
        let lanes: Vec<_> = [&f.target, &second]
            .into_iter()
            .enumerate()
            .map(|(target, root)| TargetInspection {
                target,
                logical_root: root,
                physical_directory: Some(root),
                context: &(),
                policy: &p,
                comparator: &c,
            })
            .collect();
        let out = crate::visitor::shared::inspect_group_using(
            &source,
            DirectoryRequest {
                relative: Path::new(""),
                source_directory: Some(&f.original),
                purpose: Purpose::Compare,
                admission: DirectoryAdmission::AlreadyAdmitted,
            },
            &lanes,
            &NoExecutionDemand,
            Execution::Sequential,
            &count,
            None,
        )
        .unwrap();
        assert_eq!(out[0].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison, Comparison::Equal);
        assert_eq!(
            out[1].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison,
            Comparison::Unresolved {
                code: diff_dirs_tree_observe::file::OBSERVED_CHANGE
            }
        );
        assert_eq!(count.bytes(&f.original.join("entry")), 100001);
        assert_eq!(
            count.bytes(&second.join("entry")),
            if matches!(check, ContentCheck::SampledHash(_)) { 16384 } else { 0 }
        );
    }
}

#[cfg(feature = "file-comparison")]
#[test]
fn rejected_prefix_does_not_probe_eof_or_scan_the_suffix() {
    let f = Fixture::new();
    f.both_file("entry", &vec![7; 100000]);
    file(&f.target.join("entry"), &vec![8; 100000]);
    let source = SourceSession::new(&f.original);
    let mut count = Count::new(source.resources());
    count.fail_eof = Some(f.original.join("entry"));
    let out = inspect(
        &source,
        &f.target,
        &f.target,
        &policy(),
        &RecipeComparator::new(ComparisonRecipe::content_hash()),
        &count,
    );
    assert_eq!(out[0].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison, Comparison::Different);
    assert_eq!(count.bytes(&f.original.join("entry")), 16384);
    assert_eq!(count.bytes(&f.target.join("entry")), 16384);
    assert!(!count.reads.lock().unwrap().iter().any(|(_, offset, _)| *offset >= 100000));
}

#[cfg(all(target_os = "linux", feature = "file-comparison"))]
#[test]
fn procfs_zero_stat_size_is_not_empty_content_equality() {
    let s = Path::new("/proc/version");
    let t = Path::new("/proc/sys/kernel/ostype");
    if !s.exists() || !t.exists() {
        eprintln!("SKIP procfs EOF regression: kernel identification files unavailable");
        return;
    }
    assert!(!std::fs::read(s).unwrap().is_empty());
    assert_ne!(std::fs::read(s).unwrap(), std::fs::read(t).unwrap());
    for check in [ContentCheck::SampledHash(SampleBytes::KIB16), ContentCheck::FullHash, ContentCheck::ExactBytes] {
        #[cfg(feature = "phase-diagnostics")]
        let run = PhaseRunRecorder::new(PhaseRecorderConfig::default()).unwrap();
        #[cfg(feature = "phase-diagnostics")]
        let source = SourceSession::with_phases(s, run.context());
        #[cfg(not(feature = "phase-diagnostics"))]
        let source = SourceSession::new(s);
        let c = RecipeComparator::new(ComparisonRecipe::content_hash().with_content(check));
        let p = policy();
        let out = inspect_group(
            &source,
            DirectoryRequest {
                relative: Path::new(""),
                source_directory: Some(s),
                purpose: Purpose::Compare,
                admission: DirectoryAdmission::RootGated,
            },
            &[TargetInspection {
                target: 0,
                logical_root: t,
                physical_directory: Some(t),
                context: &(),
                policy: &p,
                comparator: &c,
            }],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap();
        assert_eq!(
            out[0].outcome.as_ref().unwrap().selection().entry(SlotId(0)).comparison,
            Comparison::Unresolved {
                code: diff_dirs_tree_observe::file::OBSERVED_CHANGE
            }
        );
        #[cfg(feature = "phase-diagnostics")]
        {
            assert_eq!(run.snapshot().work_count(PhaseWorkCounter::ContentReads), 1);
            assert_eq!(run.snapshot().work_count(PhaseWorkCounter::ContentBytes), 1);
        }
    }
}

#[cfg(feature = "file-comparison")]
#[test]
fn physical_staging_paths_and_compact_facts_survive_execution_enrichment() {
    let f = Fixture::new();
    f.both_file("entry", b"matching");
    let source = SourceSession::new(&f.original);
    let count = Count::new(source.resources());
    struct Extra;
    impl ExecutionDemand for Extra {
        fn for_entry<C>(&self, _: EntrySelectionRef<'_, C>) -> SideDemands {
            SideDemands {
                source: Demand::FULL,
                target: Demand::FULL,
            }
        }
    }
    let logical = f.root.join("not-a-real-logical-target");
    let out = crate::visitor::shared::inspect_group_using(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        },
        &[TargetInspection {
            target: 0,
            logical_root: &logical,
            physical_directory: Some(&f.target),
            context: &(),
            policy: &policy(),
            comparator: &RecipeComparator::new(ComparisonRecipe::content_hash()),
        }],
        &Extra,
        Execution::Sequential,
        &count,
        None,
    )
    .unwrap();
    let facts = out[0].outcome.as_ref().unwrap().facts(SlotId(0));
    assert!(facts.source.unwrap().comparison.known().unwrap().content_full.is_some());
    assert!(facts.target.unwrap().comparison.known().unwrap().content_full.is_some());
    assert_eq!(count.bytes(&f.target.join("entry")), 8);
}
#[cfg(feature = "file-comparison")]
#[test]
fn joined_heterogeneous_recipes_share_source_full_but_not_cross_call() {
    let f = Fixture::new();
    f.both_file("entry", &vec![3; 100000]);
    let source = SourceSession::new(&f.original);
    let count = Count::new(source.resources());
    let comparators = [
        RecipeComparator::new(ComparisonRecipe::content_hash()),
        RecipeComparator::new(ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash)),
        RecipeComparator::new(ComparisonRecipe::content_hash().with_content(ContentCheck::SampledHash(SampleBytes::KIB32))),
    ];
    let p = policy();
    let lanes: Vec<_> = comparators
        .iter()
        .enumerate()
        .map(|(target, c)| TargetInspection {
            target,
            logical_root: &f.target,
            physical_directory: Some(f.target.as_path()),
            context: &(),
            policy: &p,
            comparator: c,
        })
        .collect();
    let at = DirectoryRequest {
        relative: Path::new(""),
        source_directory: Some(&f.original),
        purpose: Purpose::Compare,
        admission: DirectoryAdmission::AlreadyAdmitted,
    };
    for times in 1..=2 {
        let out = crate::visitor::shared::inspect_group_using(&source, at, &lanes, &NoExecutionDemand, Execution::Sequential, &count, None).unwrap();
        assert!(out.iter().all(|o| o.outcome.as_ref().unwrap().selection().coverage().different == 0));
        assert_eq!(count.bytes(&f.original.join("entry")), times * (100000 + 32768));
        assert!(
            out[1]
                .outcome
                .as_ref()
                .unwrap()
                .facts(SlotId(0))
                .source
                .unwrap()
                .comparison
                .known()
                .unwrap()
                .content_sample
                .is_none()
        );
    }
}
#[cfg(feature = "file-comparison")]
#[test]
fn source_optional_open_error_is_shared_and_does_not_poison_stat_lane() {
    let f = Fixture::new();
    f.both_file("entry", b"equal");
    let source = SourceSession::new(&f.original);
    let mut count = Count::new(source.resources());
    count.fail_open = Some(f.original.join("entry"));
    let recipes = [
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::content_hash(),
        ComparisonRecipe::stat(StatChecks::SIZE),
    ];
    let comparators: Vec<_> = recipes.into_iter().map(RecipeComparator::new).collect();
    let p = policy();
    let lanes: Vec<_> = comparators
        .iter()
        .enumerate()
        .map(|(target, c)| TargetInspection {
            target,
            logical_root: &f.target,
            physical_directory: Some(f.target.as_path()),
            context: &(),
            policy: &p,
            comparator: c,
        })
        .collect();
    let out = crate::visitor::shared::inspect_group_using(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        },
        &lanes,
        &NoExecutionDemand,
        Execution::Sequential,
        &count,
        None,
    )
    .unwrap();
    let a = out[0].outcome.as_ref().unwrap_err();
    let b = out[1].outcome.as_ref().unwrap_err();
    assert!(Arc::ptr_eq(a, b));
    assert!(matches!(a.as_ref(),Error::Io{path,source,..} if *path==f.original.join("entry") && source.kind()==std::io::ErrorKind::PermissionDenied));
    assert!(out[2].outcome.is_ok());
    assert_eq!(count.opens.load(Ordering::Relaxed), 1);
}
#[cfg(feature = "file-comparison")]
#[test]
fn layouts_sample_full_and_direct_share_canonical_meaning_and_skip_contents() {
    let f = Fixture::new();
    for n in ["early", "late", "equal", "empty"] {
        f.both_file(n, &vec![0; if n == "empty" { 0 } else { 150000 }]);
    }
    let source = SourceSession::new(&f.original);
    let mut count = Count::new(source.resources());
    count.mock_layout = true;
    let mut digests = Vec::new();
    for check in [LayoutCheck::SampledHash(SampleBytes::KIB16), LayoutCheck::FullHash, LayoutCheck::Direct] {
        let recipe = ComparisonRecipe::layout_hash().with_layout(check).with_content(ContentCheck::FullHash);
        let out = inspect(&source, &f.target, &f.target, &policy(), &RecipeComparator::new(recipe), &count);
        let prepared = out[0].outcome.as_ref().unwrap();
        assert_eq!(prepared.selection().coverage().different, 2);
        for (i, e) in prepared.selection().entries().enumerate() {
            let sf = prepared.facts(SlotId(i)).source.unwrap().comparison.known().unwrap();
            if e.comparison == Comparison::Different {
                assert!(sf.content_full.is_none());
            }
            if check == LayoutCheck::SampledHash(SampleBytes::KIB16) && e.name() == "early" {
                assert!(sf.layout_full.is_none());
            }
            if e.name() == "equal" && check != LayoutCheck::Direct {
                digests.push(sf.layout_full.clone());
            }
        }
    }
    assert_eq!(digests[0], digests[1]);
}

#[cfg(feature = "file-comparison")]
#[test]
fn bounded_prefix_eviction_rereads_instead_of_hashing_only_the_suffix() {
    let f = Fixture::new();
    let second = f.root.join("second");
    std::fs::create_dir(&second).unwrap();
    for i in 0..12 {
        let n = format!("file-{i:02}");
        f.both_file(&n, &vec![3; 100000]);
        file(&second.join(&n), &vec![3; 100000]);
        let mut b = vec![3; 100000];
        b[0] = 4;
        file(&f.target.join(n), &b);
    }
    let source = SourceSession::new(&f.original);
    let count = Count::new(source.resources());
    let p = policy();
    let c = RecipeComparator::new(ComparisonRecipe::content_hash());
    let lanes = [
        TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(&f.target),
            context: &(),
            policy: &p,
            comparator: &c,
        },
        TargetInspection {
            target: 1,
            logical_root: &second,
            physical_directory: Some(&second),
            context: &(),
            policy: &p,
            comparator: &c,
        },
    ];
    let out = crate::visitor::shared::inspect_group_using(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        },
        &lanes,
        &NoExecutionDemand,
        Execution::Sequential,
        &count,
        None,
    )
    .unwrap();
    assert_eq!(out[0].outcome.as_ref().unwrap().selection().coverage().different, 12);
    assert_eq!(out[1].outcome.as_ref().unwrap().selection().coverage().equal, 12);
    for i in 0..12 {
        assert_eq!(count.bytes(&f.original.join(format!("file-{i:02}"))), 100000 + if i < 4 { 16384 } else { 0 });
    }
}

#[cfg(all(unix, feature = "file-comparison"))]
#[test]
fn opened_object_replacement_symlink_fifo_and_truncation_are_unresolved() {
    use diff_dirs_tree_observe::file::{OBSERVED_CHANGE, RegularFile};
    let f = Fixture::new();
    let path = f.original.join("file");
    file(&path, b"original");
    let expected = std::fs::symlink_metadata(&path).unwrap();
    let Observed::Ready(open) = RegularFile::open(&path, &expected).unwrap() else {
        panic!()
    };
    let moved = f.original.join("moved");
    std::fs::rename(&path, &moved).unwrap();
    file(&path, b"original");
    assert_eq!(open.verify().unwrap(), Observed::Unresolved(OBSERVED_CHANGE));
    assert!(matches!(RegularFile::open(&path, &expected).unwrap(), Observed::Unresolved(OBSERVED_CHANGE)));
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    assert!(matches!(RegularFile::open(&path, &expected).unwrap(), Observed::Unresolved(OBSERVED_CHANGE)));
    std::fs::remove_file(&path).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
    assert!(matches!(RegularFile::open(&path, &expected).unwrap(), Observed::Unresolved(OBSERVED_CHANGE)));
    std::fs::OpenOptions::new().write(true).open(&moved).unwrap().set_len(2).unwrap();
    assert_eq!(open.verify().unwrap(), Observed::Unresolved(OBSERVED_CHANGE));
}

/// Explicit existing Btrfs scratch root; no mounts, privilege escalation or
/// fallback copies. Missing opt-in is a capability skip, not backend evidence.
#[cfg(all(target_os = "linux", feature = "file-comparison"))]
#[test]
fn live_btrfs_cross_subvolume_reflinks_independent_maps_inline_and_compression() {
    let Some(root) = std::env::var_os("DIFF_DIRS_BTRFS_TEST_ROOT") else {
        eprintln!("SKIP live Btrfs: set DIFF_DIRS_BTRFS_TEST_ROOT to an owned existing Btrfs directory");
        return;
    };
    // Never create subvolumes in a read-only-observation test: some mounts allow
    // creation but forbid unprivileged deletion. Supply two existing roots in
    // different subvolumes to exercise the cross-subvolume contract.
    let target_root = std::env::var_os("DIFF_DIRS_BTRFS_TARGET_ROOT").unwrap_or_else(|| root.clone());
    let source_fixture = Fixture::new_in(Path::new(&root));
    let target_fixture = Fixture::new_in(Path::new(&target_root));
    let (s, t) = (&source_fixture.original, &target_fixture.target);
    let mut state = 123456789_u64;
    let bytes: Vec<u8> = (0..262144)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    file(&s.join("reflink"), &bytes);
    std::fs::File::open(s.join("reflink")).unwrap().sync_all().unwrap();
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
        std::fs::File::create(root.join("holes")).unwrap().set_len(200000).unwrap();
    }
    let source = SourceSession::new(s);
    let count = Count::new(source.resources());
    let mut source_digests = Vec::new();
    for check in [LayoutCheck::SampledHash(SampleBytes::KIB16), LayoutCheck::FullHash, LayoutCheck::Direct] {
        let out = inspect(
            &source,
            t,
            t,
            &policy(),
            &RecipeComparator::new(ComparisonRecipe::layout_hash().with_layout(check)),
            &count,
        );
        let prepared = out[0].outcome.as_ref().unwrap();
        for (i, e) in prepared.selection().entries().enumerate() {
            match e.name().to_str().unwrap() {
                "reflink" | "holes" => assert_eq!(e.comparison, Comparison::Equal, "{:?} {:?}", check, e.name()),
                "independent" => assert_eq!(e.comparison, Comparison::Different, "{:?}", check),
                "inline" => {
                    if e.comparison == Comparison::Different {
                        eprintln!("SKIP inline unsupported check: fixture was allocated as linear extents");
                    } else {
                        assert_eq!(
                            e.comparison,
                            Comparison::Unsupported {
                                code: diff_dirs_tree_observe::file::UNSUPPORTED_MAPPING
                            }
                        );
                    }
                }
                _ => unreachable!(),
            }
            if e.name() == "reflink" {
                let facts = prepared.facts(SlotId(i));
                let sf = facts.source.unwrap().comparison.known().unwrap();
                let tf = facts.target.unwrap().comparison.known().unwrap();
                assert_eq!(sf.layout_domain, tf.layout_domain);
                if std::env::var_os("DIFF_DIRS_BTRFS_TARGET_ROOT").is_some() {
                    assert_ne!(sf.layout_binding.unwrap().subvolume, tf.layout_binding.unwrap().subvolume);
                }
                if check != LayoutCheck::Direct {
                    source_digests.push(sf.layout_full.clone());
                }
            }
        }
    }
    assert_eq!(source_digests[0], source_digests[1]);
    // Force a separate, compressible extent, independently of the host's mount
    // default. A rejected property is an explicit fixture capability skip.
    let out = std::process::Command::new("btrfs")
        .args(["property", "set"])
        .arg(s)
        .args(["compression", "zstd"])
        .output()
        .unwrap();
    if out.status.success() {
        file(&s.join("compressed"), &vec![b'z'; 1024 * 1024]);
        std::fs::File::open(s.join("compressed")).unwrap().sync_all().unwrap();
        let out = std::process::Command::new("cp")
            .arg("--reflink=always")
            .arg(s.join("compressed"))
            .arg(t.join("compressed"))
            .output()
            .unwrap();
        assert!(out.status.success());
        // The session's retained listing intentionally belongs to its generation;
        // use a new session to admit the newly created compressed name.
        let fresh = SourceSession::new(s);
        let fresh_count = Count::new(fresh.resources());
        let out = inspect(&fresh, t, t, &policy(), &RecipeComparator::new(ComparisonRecipe::layout_hash()), &fresh_count);
        let e = out[0]
            .outcome
            .as_ref()
            .unwrap()
            .selection()
            .entries()
            .find(|e| e.name() == "compressed")
            .unwrap();
        assert_eq!(
            e.comparison,
            Comparison::Unsupported {
                code: diff_dirs_tree_observe::file::UNSUPPORTED_MAPPING
            }
        );
    } else {
        eprintln!("SKIP compressed fixture: {:?}", out);
    }
}

#[cfg(all(feature = "file-comparison", feature = "phase-diagnostics"))]
#[test]
fn reached_diagnostics_count_actual_bytes_source_reuse_and_idle_bounds() {
    use diff_dirs_measure_phases::{RecorderConfig, RunRecorder, WorkCounter as W};
    let f = Fixture::new();
    f.both_file("entry", &vec![9; 100000]);
    let second = f.root.join("second");
    std::fs::create_dir(&second).unwrap();
    file(&second.join("entry"), &vec![9; 100000]);
    file(&f.target.join("entry"), &vec![8; 100000]);
    let run = RunRecorder::new(RecorderConfig {
        coverage: "selected-comparisons-v1",
        ..RecorderConfig::default()
    })
    .unwrap();
    let source = SourceSession::with_phases(&f.original, run.context());
    let p = policy();
    let c = RecipeComparator::new(ComparisonRecipe::content_hash());
    let lanes = [
        TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(f.target.as_path()),
            context: &(),
            policy: &p,
            comparator: &c,
        },
        TargetInspection {
            target: 1,
            logical_root: &second,
            physical_directory: Some(second.as_path()),
            context: &(),
            policy: &p,
            comparator: &c,
        },
    ];
    let out = inspect_group(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        },
        &lanes,
        &NoExecutionDemand,
        &InspectionEpoch::new(),
        Execution::Sequential,
    )
    .unwrap();
    assert!(out.iter().all(|o| o.outcome.is_ok()));
    let snapshot = run.snapshot();
    assert_eq!(snapshot.work_count(W::ContentBytes), 216384);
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

#[cfg(feature = "file-comparison")]
#[test]
fn full_only_peer_resumes_a_sampled_source_continuation() {
    let f = Fixture::new();
    f.both_file("entry", &vec![3; 100000]);
    let second = f.root.join("second");
    std::fs::create_dir(&second).unwrap();
    file(&second.join("entry"), &vec![3; 100000]);
    file(&f.target.join("entry"), &vec![4; 100000]);
    let source = SourceSession::new(&f.original);
    let count = Count::new(source.resources());
    let p = policy();
    let sampled = RecipeComparator::new(ComparisonRecipe::content_hash());
    let full = RecipeComparator::new(ComparisonRecipe::content_hash().with_content(ContentCheck::FullHash));
    let lanes = [
        TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(f.target.as_path()),
            context: &(),
            policy: &p,
            comparator: &sampled,
        },
        TargetInspection {
            target: 1,
            logical_root: &second,
            physical_directory: Some(second.as_path()),
            context: &(),
            policy: &p,
            comparator: &full,
        },
    ];
    let out = crate::visitor::shared::inspect_group_using(
        &source,
        DirectoryRequest {
            relative: Path::new(""),
            source_directory: Some(&f.original),
            purpose: Purpose::Compare,
            admission: DirectoryAdmission::AlreadyAdmitted,
        },
        &lanes,
        &NoExecutionDemand,
        Execution::Sequential,
        &count,
        None,
    )
    .unwrap();
    assert_eq!(out[0].outcome.as_ref().unwrap().selection().coverage().different, 1);
    assert_eq!(out[1].outcome.as_ref().unwrap().selection().coverage().equal, 1);
    assert_eq!(count.bytes(&f.original.join("entry")), 100000);
}

#[cfg(all(feature = "file-comparison", feature = "parallel"))]
#[test]
fn wide_parallel_lanes_keep_contextual_recipes_and_compact_evidence_isolated() {
    struct Contextual;
    impl Policy for Contextual {
        type Context = ();
        fn identity(&self) -> &SemanticId {
            Mirror.identity()
        }
        fn initial_context(&self) {}
        fn shape(&self, _: &(), choices: &mut ShapeChoices<'_, ()>) -> Result<(), CheckError> {
            for mut e in choices.entries_mut() {
                if e.name().to_str().unwrap().trim_start_matches("file-").parse::<usize>().unwrap() % 2 == 0 {
                    e.set_comparison(ComparisonRecipe::stat(StatChecks::SIZE));
                }
            }
            Ok(())
        }
    }
    let f = Fixture::new();
    for i in 0..96 {
        f.both_file(format!("file-{i:03}"), &vec![i as u8; 1024]);
    }
    let source = SourceSession::new(&f.original);
    let count = Count::new(source.resources());
    let c = RecipeComparator::new(ComparisonRecipe::content_hash());
    let lanes: Vec<_> = (0..2)
        .map(|target| TargetInspection {
            target,
            logical_root: &f.target,
            physical_directory: Some(f.target.as_path()),
            context: &(),
            policy: &Contextual,
            comparator: &c,
        })
        .collect();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    for execution in [Execution::Sequential, Execution::Parallel] {
        let out = pool.install(|| {
            crate::visitor::shared::inspect_group_using(
                &source,
                DirectoryRequest {
                    relative: Path::new(""),
                    source_directory: Some(&f.original),
                    purpose: Purpose::Compare,
                    admission: DirectoryAdmission::AlreadyAdmitted,
                },
                &lanes,
                &NoExecutionDemand,
                execution,
                &count,
                None,
            )
            .unwrap()
        });
        for o in out {
            let p = o.outcome.unwrap();
            assert_eq!(p.selection().coverage().equal, 96);
            for i in 0..96 {
                assert_eq!(p.facts(SlotId(i)).source.unwrap().comparison.known().is_some(), i % 2 != 0);
            }
        }
    }
    for i in 0..96 {
        assert_eq!(count.bytes(&f.original.join(format!("file-{i:03}"))), if i % 2 == 0 { 0 } else { 2048 });
    }
}
