use crate::acquire::{Acquire, Physical};
use crate::test_support::{Fixture, file};
use crate::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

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
        }
    }
    #[cfg(feature = "file-comparison")]
    pub(crate) fn bytes(&self, path: &Path) -> usize {
        self.reads.lock().unwrap().iter().filter(|(p, _, _)| p == path).map(|(_, _, n)| n).sum()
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
    fn link(&self, p: &Path) -> Result<PathBuf, Error> {
        self.physical.link(p)
    }
    #[cfg(feature = "file-comparison")]
    fn open_regular(&self, p: &Path, m: &std::fs::Metadata) -> Result<Observed<diff_dirs_tree_observe::file::RegularFile>, Error> {
        self.opens.fetch_add(1, Ordering::Relaxed);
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
    fn read_at(&self, f: &diff_dirs_tree_observe::file::RegularFile, b: &mut [u8], at: u64) -> Result<usize, Error> {
        let n = if self.short_reads { b.len().min(613) } else { b.len() };
        let got = self.physical.read_at(f, &mut b[..n], at)?;
        self.reads.lock().unwrap().push((f.path().to_owned(), at, got));
        Ok(got)
    }
    #[cfg(feature = "file-comparison")]
    fn layout_binding(&self, f: &diff_dirs_tree_observe::file::RegularFile) -> Result<Observed<diff_dirs_tree_observe::layout::LayoutBinding>, Error> {
        if !self.mock_layout {
            return self.physical.layout_binding(f);
        }
        Ok(Observed::Ready(diff_dirs_tree_observe::layout::LayoutBinding {
            domain: LayoutDomain {
                unique_mount: 42,
                filesystem: [7; 16],
            },
            subvolume: if f.path().to_string_lossy().contains("target") { 2 } else { 1 },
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
        let early = f.path().file_name().unwrap() == "early" && f.path().to_string_lossy().contains("target");
        let late = f.path().file_name().unwrap() == "late" && f.path().to_string_lossy().contains("target");
        let split = 65536.min(len);
        let records = if late {
            vec![RawExtent::new(0, 1000000, split, 0), RawExtent::new(split, 2000000, len - split, 1)]
        } else {
            vec![RawExtent::new(0, if early { 3000000 } else { 1000000 }, len, 1 | 0x2000)]
        };
        Ok(Observed::Ready(LayoutPage {
            extents: records.into_iter().filter(|e| e.logical + e.length > start && e.logical < end).collect(),
        }))
    }
}
fn inspect<M: Comparator>(
    source: &SourceSession,
    target: &Path,
    physical: &Path,
    p: &PolicyFor,
    c: &M,
    count: &impl Acquire,
) -> Vec<TargetComparison<PreparedDirectory<()>>> {
    crate::visitor::shared::inspect_group_using(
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
    .unwrap()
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
