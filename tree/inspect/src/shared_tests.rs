use diff_dirs_tree_observe as observe;
use std::error::Error as _;
use std::fmt;
use std::fs;
use std::io;
use std::sync::{Mutex, Weak};

use super::*;
use crate::PairedRoots;
use crate::test_support::{Fixture, file};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Root,
    List,
    Stat,
    Link,
    Compare,
}

#[derive(Debug)]
struct Marker;
impl fmt::Display for Marker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("original injected cause")
    }
}
impl std::error::Error for Marker {}

enum Fault {
    Raw(Call, PathBuf, i32),
    Custom(Call, PathBuf, Arc<Marker>),
}

#[derive(Default)]
struct Counted {
    calls: Mutex<Vec<(Call, PathBuf)>>,
    faults: Vec<Fault>,
    facts: Mutex<Vec<Weak<Facts>>>,
}

impl Counted {
    fn before(&self, call: Call, path: &Path, operation: &'static str) -> Result<(), Error> {
        self.calls.lock().unwrap().push((call, path.to_path_buf()));
        for fault in &self.faults {
            let error = match fault {
                Fault::Raw(c, p, raw) if *c == call && p == path => io::Error::from_raw_os_error(*raw),
                Fault::Custom(c, p, marker) if *c == call && p == path => io::Error::other(Arc::clone(marker)),
                _ => continue,
            };
            return Err(Error::io(path.to_path_buf(), operation, error));
        }
        Ok(())
    }
    fn count(&self, call: Call, path: &Path) -> usize {
        self.calls.lock().unwrap().iter().filter(|(c, p)| *c == call && p == path).count()
    }
    fn under(&self, call: Call, root: &Path) -> usize {
        self.calls.lock().unwrap().iter().filter(|(c, p)| *c == call && p.starts_with(root)).count()
    }
    fn assert_released(&self) {
        assert!(
            self.facts.lock().unwrap().iter().all(|facts| facts.upgrade().is_none()),
            "source fact retained after reduction"
        );
    }
}

impl Acquire for Counted {
    fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error> {
        self.before(Call::List, path, "read directory")?;
        Physical::new(&ObservationResources::default()).list(path)
    }
    fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error> {
        self.before(Call::Stat, &entry.path(), "inspect entry")?;
        Physical::new(&ObservationResources::default()).metadata(entry)
    }
    fn root_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        self.before(Call::Root, path, "inspect root")?;
        Physical::new(&ObservationResources::default()).root_metadata(path)
    }
    fn path_metadata(&self, path: &Path) -> Result<Metadata, Error> {
        self.before(Call::Stat, path, "inspect entry")?;
        Physical::new(&ObservationResources::default()).path_metadata(path)
    }
    fn link(&self, path: &Path) -> Result<PathBuf, Error> {
        self.before(Call::Link, path, "read symlink")?;
        Physical::new(&ObservationResources::default()).link(path)
    }
    fn source_acquired(&self, facts: &Arc<Facts>) {
        self.facts.lock().unwrap().push(Arc::downgrade(facts));
    }
    fn before_compare(&self, path: &Path) -> Result<(), Error> {
        self.before(Call::Compare, path, "read modification time")
    }
}

fn executions() -> &'static [Execution] {
    #[cfg(feature = "parallel")]
    {
        &[Execution::Sequential, Execution::Parallel]
    }
    #[cfg(not(feature = "parallel"))]
    {
        &[Execution::Sequential]
    }
}

fn targets(f: &Fixture, count: usize) -> Vec<PathBuf> {
    let mut targets = vec![f.target.clone()];
    for index in 1..count {
        let path = f.root.join(format!("target-{index}"));
        fs::create_dir(&path).unwrap();
        targets.push(path);
    }
    targets
}

#[derive(Clone, Copy, Default)]
enum Mode {
    #[default]
    Normal,
    PreserveRoot,
    RefuseEarly,
    RefuseLate,
    PreserveSpecials,
    ForceEqual,
}

#[derive(Default)]
struct Policy<'a> {
    mode: Mode,
    preserve: &'a [&'a str],
    stop: &'a [&'a str],
    census: Option<&'a Counted>,
    seen: Option<&'a Mutex<Vec<(PathBuf, usize)>>>,
}

impl Visitor for Policy<'_> {
    fn early(&self, names: &mut Names) -> Result<(), CheckError> {
        if names.is_root() {
            if matches!(self.mode, Mode::PreserveRoot) {
                names.entries_mut().next().unwrap().preserve_tree();
            }
            return Ok(());
        }
        if let Some(census) = self.census {
            assert!(!census.calls.lock().unwrap().iter().any(|(call, _)| matches!(call, Call::Stat | Call::Link)));
        }
        if matches!(self.mode, Mode::RefuseEarly) {
            return Err(names.entries()[0].refuse("early refused"));
        }
        for name in names.entries_mut() {
            if self.preserve.iter().any(|preserve| name.name() == *preserve) {
                name.preserve_tree();
            }
        }
        Ok(())
    }
    fn late(&self, operations: &mut Operations) -> Result<(), CheckError> {
        if operations.is_root() {
            return Ok(());
        }
        if matches!(self.mode, Mode::RefuseLate) {
            return Err(operations.entries()[0].refuse("late refused"));
        }
        for entry in operations.entries_mut() {
            if let (Some(seen), Some(source)) = (self.seen, entry.source()) {
                seen.lock()
                    .unwrap()
                    .push((entry.relative_path().to_path_buf(), std::ptr::from_ref(source) as usize));
            }
            if self.stop.iter().any(|stop| entry.name() == *stop) || (matches!(self.mode, Mode::PreserveSpecials) && entry.comparison().is_none()) {
                entry.preserve_tree();
            }
            if matches!(self.mode, Mode::ForceEqual) && entry.name() == "equal" {
                entry.set_action(Action::InstallLeaf);
            }
        }
        Ok(())
    }
}

fn requests<V>(visitors: &[V]) -> Vec<TargetVisitor<'_, V>> {
    visitors.iter().enumerate().map(|(target, visitor)| TargetVisitor { target, visitor }).collect()
}

fn io_cause(error: &Error) -> &io::Error {
    let Error::Io { source, .. } = error else {
        panic!("not physical I/O: {error:?}")
    };
    assert!(std::ptr::eq(error.source().unwrap().downcast_ref::<io::Error>().unwrap(), source));
    source
}

#[test]
fn source_once_facts_are_shared_and_released_after_reduced_publication() {
    for &execution in executions() {
        let f = Fixture::new();
        let targets = targets(&f, 2);
        file(&f.original.join("a-file"), b"source");
        file(&f.original.join("only-source"), b"source");
        file(&f.original.join("hidden"), b"excluded");
        fs::create_dir(f.original.join("c-dir")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("missing//./literal", f.original.join("b-link")).unwrap();
        for target in &targets {
            file(&target.join("a-file"), b"old");
            file(&target.join("hidden"), b"excluded");
            fs::create_dir(target.join("c-dir")).unwrap();
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink("missing//./literal", target.join("b-link")).unwrap();
                std::os::unix::fs::symlink("not-needed", target.join("extra-link")).unwrap();
            }
        }
        let counted = Counted::default();
        let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
        let seen = Mutex::new(Vec::new());
        let visitors = [
            Policy {
                preserve: &["hidden"],
                census: Some(&counted),
                seen: Some(&seen),
                ..Policy::default()
            },
            Policy {
                preserve: &["hidden"],
                census: Some(&counted),
                seen: Some(&seen),
                ..Policy::default()
            },
        ];
        let compared = roots.inspect_using(Path::new(""), &requests(&visitors), execution, &counted).unwrap();
        assert_eq!(counted.count(Call::Root, &f.original), 1);
        assert_eq!(counted.count(Call::List, &f.original), 1);
        assert_eq!(counted.count(Call::Stat, &f.original.join("hidden")), 0);
        for name in ["a-file", "c-dir", "only-source"] {
            assert_eq!(counted.count(Call::Stat, &f.original.join(name)), 1);
            let pointers: Vec<_> = seen
                .lock()
                .unwrap()
                .iter()
                .filter(|(path, _)| path == Path::new(name))
                .map(|(_, p)| *p)
                .collect();
            assert_eq!(pointers.len(), 2);
            assert_eq!(pointers[0], pointers[1], "full source facts were copied per lane");
        }
        #[cfg(unix)]
        {
            assert_eq!(counted.count(Call::Stat, &f.original.join("b-link")), 1);
            assert_eq!(counted.count(Call::Link, &f.original.join("b-link")), 1);
        }
        for (index, result) in compared.into_iter().enumerate() {
            assert_eq!(result.target, index);
            let comparison = result.outcome.unwrap();
            assert_eq!(comparison.coverage().excluded, 1);
            assert_eq!(comparison.paired_children(), [OsString::from("c-dir")]);
            assert_eq!(counted.count(Call::List, &targets[index]), 1);
            assert_eq!(counted.count(Call::Root, &targets[index]), 1);
            #[cfg(unix)]
            {
                assert_eq!(counted.count(Call::Link, &targets[index].join("b-link")), 1);
                assert_eq!(counted.count(Call::Link, &targets[index].join("extra-link")), 0);
            }
        }
        counted.assert_released();
    }
}

#[test]
fn full_group_reduction_matches_independent_pairs_for_different_shapes_and_policies() {
    for &execution in executions() {
        let f = Fixture::new();
        let targets = targets(&f, 3);
        for name in ["paired", "stopped", "missing", "collision"] {
            fs::create_dir(f.original.join(name)).unwrap();
        }
        file(&f.original.join("equal"), b"same");
        file(&f.original.join("changed"), b"different source");
        for target in &targets {
            fs::create_dir(target.join("paired")).unwrap();
            fs::create_dir(target.join("stopped")).unwrap();
            fs::create_dir(target.join("extra")).unwrap();
            file(&target.join("collision"), b"leaf");
            file(&target.join("equal"), b"same");
            file(&target.join("changed"), b"old");
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let name = OsString::from_vec(vec![b'n', 0xff]);
            file(&f.original.join(name), b"native source-only");
            std::os::unix::fs::symlink("literal//./missing", f.original.join("link")).unwrap();
            for target in &targets {
                std::os::unix::fs::symlink("literal/missing", target.join("link")).unwrap();
            }
        }
        let visitors = [
            Policy::default(),
            Policy {
                preserve: &["missing", "changed"],
                stop: &["stopped"],
                ..Policy::default()
            },
            Policy {
                mode: Mode::PreserveRoot,
                ..Policy::default()
            },
        ];
        let roots = SharedRoots::new(&f.original, &targets).unwrap();
        let grouped = roots.inspect_visitor(Path::new(""), &requests(&visitors), execution).unwrap();
        for (index, outcome) in grouped.into_iter().enumerate() {
            let paired = PairedRoots::new(&f.original, &targets[index])
                .unwrap()
                .inspect_visitor(PathBuf::new(), execution, &visitors[index])
                .unwrap()
                .into_comparison();
            assert_eq!(outcome.outcome.unwrap(), paired);
        }
    }
}

#[test]
fn failed_source_fact_only_reaches_demanding_lanes_and_all_preservation_avoids_acquisition() {
    let f = Fixture::new();
    let targets = targets(&f, 2);
    file(&f.original.join("secret"), b"not universally excluded");
    for preserve_both in [false, true] {
        let counted = Counted {
            faults: vec![Fault::Raw(Call::Stat, f.original.join("secret"), 5)],
            ..Counted::default()
        };
        let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
        let visitors = [
            Policy {
                preserve: &["secret"],
                ..Policy::default()
            },
            Policy {
                preserve: if preserve_both { &["secret"] } else { &[] },
                ..Policy::default()
            },
        ];
        let mut results = roots
            .inspect_using(Path::new(""), &requests(&visitors), Execution::Sequential, &counted)
            .unwrap()
            .into_iter();
        assert_eq!(results.next().unwrap().outcome.unwrap().coverage().excluded, 1);
        let second = results.next().unwrap().outcome;
        if preserve_both {
            assert_eq!(second.unwrap().coverage().excluded, 1);
        } else {
            let error = second.unwrap_err();
            assert_eq!(error.path(), f.original.join("secret"));
            assert_eq!(io_cause(&error).raw_os_error(), Some(5));
        }
        assert_eq!(counted.count(Call::Stat, &f.original.join("secret")), usize::from(!preserve_both));
        counted.assert_released();
    }
}

#[test]
fn root_preservation_reuses_binding_metadata_and_does_not_demand_failed_listing() {
    let f = Fixture::new();
    let targets = targets(&f, 2);
    for preserve_both in [false, true] {
        let counted = Counted {
            faults: vec![Fault::Raw(Call::List, f.original.clone(), 5)],
            ..Counted::default()
        };
        let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
        let visitors = [
            Policy {
                mode: Mode::PreserveRoot,
                ..Policy::default()
            },
            Policy {
                mode: if preserve_both { Mode::PreserveRoot } else { Mode::Normal },
                ..Policy::default()
            },
        ];
        let mut results = roots
            .inspect_using(Path::new(""), &requests(&visitors), Execution::Sequential, &counted)
            .unwrap()
            .into_iter();
        let preserved = results.next().unwrap().outcome.unwrap();
        assert!(preserved.is_root());
        assert_eq!(preserved.coverage().excluded, 1);
        assert_eq!(preserved.coverage().deviated, 1);
        assert!(preserved.paired_children().is_empty());
        assert_eq!(results.next().unwrap().outcome.is_ok(), preserve_both);
        assert_eq!(counted.under(Call::List, &f.original), usize::from(!preserve_both));
        assert_eq!(counted.under(Call::Stat, &f.original), 0);
        assert_eq!(counted.count(Call::Root, &f.original), 1);
    }
}

#[test]
fn source_listing_failure_is_shared_original_cause_before_target_listing_or_early() {
    let f = Fixture::new();
    let targets = targets(&f, 2);
    let marker = Arc::new(Marker);
    let counted = Counted {
        faults: vec![
            Fault::Custom(Call::List, f.original.clone(), Arc::clone(&marker)),
            Fault::Raw(Call::List, targets[0].clone(), 13),
        ],
        ..Counted::default()
    };
    let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
    let visitors = [
        Policy {
            mode: Mode::RefuseEarly,
            ..Policy::default()
        },
        Policy::default(),
    ];
    let results = roots
        .inspect_using(Path::new(""), &requests(&visitors), Execution::Sequential, &counted)
        .unwrap();
    let a = results[0].outcome.as_ref().unwrap_err();
    let b = results[1].outcome.as_ref().unwrap_err();
    assert!(Arc::ptr_eq(a, b));
    let io = io_cause(a);
    assert!(Arc::ptr_eq(io.get_ref().unwrap().downcast_ref::<Arc<Marker>>().unwrap(), &marker));
    assert_eq!(counted.count(Call::List, &targets[0]), 0);
    assert_eq!(counted.count(Call::List, &targets[1]), 0);
}

#[test]
fn target_listing_and_early_failures_precede_cached_source_failures_per_lane() {
    let f = Fixture::new();
    let targets = targets(&f, 3);
    file(&f.original.join("z-source"), b"demanded by the third lane");
    let counted = Counted {
        faults: vec![
            Fault::Raw(Call::List, targets[0].clone(), 13),
            Fault::Raw(Call::Stat, f.original.join("z-source"), 5),
        ],
        ..Counted::default()
    };
    let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
    let visitors = [
        Policy::default(),
        Policy {
            mode: Mode::RefuseEarly,
            ..Policy::default()
        },
        Policy::default(),
    ];
    let results = roots
        .inspect_using(Path::new(""), &requests(&visitors), Execution::Sequential, &counted)
        .unwrap();
    let a = results[0].outcome.as_ref().unwrap_err();
    assert_eq!(a.path(), targets[0]);
    assert_eq!(io_cause(a).raw_os_error(), Some(13));
    let b = results[1].outcome.as_ref().unwrap_err();
    assert!(matches!(b.as_ref(), Error::Refused { .. }));
    assert_eq!(b.path(), targets[1].join("z-source"));
    let c = results[2].outcome.as_ref().unwrap_err();
    assert_eq!(c.path(), f.original.join("z-source"));
    assert_eq!(io_cause(c).raw_os_error(), Some(5));
    assert_eq!(counted.count(Call::Stat, &f.original.join("z-source")), 1);
}

#[test]
fn earlier_target_fact_wins_over_later_source_fact_and_same_name_source_wins() {
    for &execution in executions() {
        for source_first in [false, true] {
            let f = Fixture::new();
            let targets = targets(&f, 2);
            for name in ["a-error", "z-error"] {
                file(&f.original.join(name), b"source");
                for target in &targets {
                    file(&target.join(name), b"target");
                }
            }
            // Force wide source and lane metadata phases, not merely the
            // Execution flag on a tiny serial batch.
            for index in 0..80 {
                let name = format!("m-{index:03}");
                file(&f.original.join(&name), b"same");
                for target in &targets {
                    file(&target.join(&name), b"same");
                }
            }
            let mut faults = vec![
                Fault::Raw(Call::Stat, targets[0].join("a-error"), 13),
                Fault::Raw(Call::Stat, f.original.join("z-error"), 5),
            ];
            if source_first {
                faults.push(Fault::Raw(Call::Stat, f.original.join("a-error"), 2));
            }
            let counted = Counted { faults, ..Counted::default() };
            let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
            let visitors = [
                Policy::default(),
                Policy {
                    preserve: &["a-error"],
                    ..Policy::default()
                },
            ];
            let results = roots.inspect_using(Path::new(""), &requests(&visitors), execution, &counted).unwrap();
            let first = results[0].outcome.as_ref().unwrap_err();
            assert_eq!(
                first.path(),
                if source_first {
                    f.original.join("a-error")
                } else {
                    targets[0].join("a-error")
                }
            );
            assert_eq!(io_cause(first).raw_os_error(), Some(if source_first { 2 } else { 13 }));
            assert_eq!(results[1].outcome.as_ref().unwrap_err().path(), f.original.join("z-error"));
            assert_eq!(counted.count(Call::Stat, &f.original.join("z-error")), 1);
            if source_first {
                assert_eq!(counted.count(Call::Stat, &targets[0].join("a-error")), 0);
            }
            counted.assert_released();
        }
    }
}

#[cfg(unix)]
#[test]
fn source_readlink_failure_is_cached_once_and_keeps_name_side_precedence() {
    let f = Fixture::new();
    let targets = targets(&f, 3);
    file(&f.original.join("a-file"), b"source");
    std::os::unix::fs::symlink("missing", f.original.join("z-link")).unwrap();
    for target in &targets {
        file(&target.join("a-file"), b"target");
        file(&target.join("z-link"), b"target");
    }
    let counted = Counted {
        faults: vec![
            Fault::Raw(Call::Link, f.original.join("z-link"), 5),
            Fault::Raw(Call::Stat, targets[0].join("a-file"), 13),
        ],
        ..Counted::default()
    };
    let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
    let visitors = [Policy::default(), Policy::default(), Policy::default()];
    let results = roots
        .inspect_using(Path::new(""), &requests(&visitors), Execution::Sequential, &counted)
        .unwrap();
    assert_eq!(results[0].outcome.as_ref().unwrap_err().path(), targets[0].join("a-file"));
    let a = results[1].outcome.as_ref().unwrap_err();
    let b = results[2].outcome.as_ref().unwrap_err();
    assert!(Arc::ptr_eq(a, b));
    assert_eq!(a.path(), f.original.join("z-link"));
    assert_eq!(io_cause(a).raw_os_error(), Some(5));
    assert_eq!(counted.count(Call::Stat, &f.original.join("z-link")), 1);
    assert_eq!(counted.count(Call::Link, &f.original.join("z-link")), 1);
    assert_eq!(counted.count(Call::Stat, &targets[1].join("z-link")), 0);
}

#[cfg(unix)]
#[test]
fn unsupported_facts_reach_each_late_visitor_before_lane_local_validation() {
    let f = Fixture::new();
    let targets = targets(&f, 3);
    let _socket = std::os::unix::net::UnixListener::bind(f.original.join("special")).unwrap();
    let counted = Counted::default();
    let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
    let visitors = [
        Policy {
            mode: Mode::PreserveSpecials,
            ..Policy::default()
        },
        Policy::default(),
        Policy {
            mode: Mode::RefuseLate,
            ..Policy::default()
        },
    ];
    let mut results = roots
        .inspect_using(Path::new(""), &requests(&visitors), Execution::Sequential, &counted)
        .unwrap()
        .into_iter();
    let preserved = results.next().unwrap().outcome.unwrap();
    assert!(preserved.diff().is_empty());
    assert_eq!(preserved.coverage().deviated, 1);
    assert_eq!(preserved.coverage().planned, 0);
    assert!(matches!(results.next().unwrap().outcome.unwrap_err().as_ref(), Error::UnsupportedEntry { path } if *path == f.original.join("special")));
    assert!(matches!(results.next().unwrap().outcome.unwrap_err().as_ref(), Error::Refused { path, .. } if *path == targets[2].join("special")));
    assert_eq!(counted.count(Call::Stat, &f.original.join("special")), 1);
    counted.assert_released();
}

#[test]
fn invalid_action_refuses_only_its_lane_without_a_partial_reduced_result() {
    let f = Fixture::new();
    let targets = targets(&f, 2);
    file(&f.original.join("equal"), b"equal");
    file(&f.original.join("new"), b"must not be partially published");
    for target in &targets {
        file(&target.join("equal"), b"equal");
    }
    let visitors = [
        Policy {
            mode: Mode::ForceEqual,
            ..Policy::default()
        },
        Policy::default(),
    ];
    let roots = SharedRoots::new(&f.original, &targets).unwrap();
    let mut results = roots
        .inspect_visitor(Path::new(""), &requests(&visitors), Execution::Sequential)
        .unwrap()
        .into_iter();
    let error = results.next().unwrap().outcome.unwrap_err();
    assert_eq!(error.path(), targets[0].join("equal"));
    assert!(matches!(error.as_ref(), Error::Refused { .. }));
    assert_eq!(results.next().unwrap().outcome.unwrap().diff().files.added, [OsString::from("new")]);
}

#[test]
fn invalid_input_is_atomic_and_empty_or_subset_requests_do_not_observe_other_lanes() {
    let f = Fixture::new();
    let targets = targets(&f, 2);
    let counted = Counted::default();
    let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
    let visitor = NoVisitor;
    let before = counted.calls.lock().unwrap().len();
    for requests in [
        vec![TargetVisitor { target: 2, visitor: &visitor }],
        vec![TargetVisitor { target: 1, visitor: &visitor }, TargetVisitor { target: 0, visitor: &visitor }],
        vec![TargetVisitor { target: 0, visitor: &visitor }, TargetVisitor { target: 0, visitor: &visitor }],
    ] {
        assert!(roots.inspect_using(Path::new(""), &requests, Execution::Sequential, &counted).is_err());
    }
    assert!(
        roots
            .inspect_using(
                Path::new("../escape"),
                &[TargetVisitor { target: 0, visitor: &visitor }],
                Execution::Sequential,
                &counted
            )
            .is_err()
    );
    assert!(
        roots
            .inspect_using::<NoVisitor>(Path::new(""), &[], Execution::Sequential, &counted)
            .unwrap()
            .is_empty()
    );
    assert_eq!(counted.calls.lock().unwrap().len(), before);
    let results = roots
        .inspect_using(
            Path::new(""),
            &[TargetVisitor { target: 1, visitor: &visitor }],
            Execution::Sequential,
            &counted,
        )
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].target, 1);
    assert_eq!(counted.count(Call::List, &targets[0]), 0);
    assert_eq!(counted.count(Call::List, &targets[1]), 1);
}

#[test]
fn binding_errors_are_source_first_target_tagged_and_never_list_interiors() {
    let f = Fixture::new();
    let targets = targets(&f, 2);
    let missing = f.root.join("missing");
    let counted = Counted::default();
    assert!(matches!(
        SharedRoots::bind_using(&missing, targets.clone(), &counted),
        Err(SharedBindError::Source(_))
    ));
    assert_eq!(counted.calls.lock().unwrap().as_slice(), [(Call::Root, missing)]);
    let counted = Counted::default();
    let leaf = f.root.join("leaf");
    file(&leaf, b"not a directory");
    assert!(
        matches!(SharedRoots::bind_using(&f.original, vec![targets[0].clone(), leaf.clone()], &counted), Err(SharedBindError::Target { target: 1, error: Error::NotDirectory { path } }) if path == leaf)
    );
    assert_eq!(counted.count(Call::Root, &f.original), 1);
    assert_eq!(counted.count(Call::Root, &targets[0]), 1);
    assert!(!counted.calls.lock().unwrap().iter().any(|(call, _)| *call == Call::List));
    assert!(matches!(SharedRoots::new(&f.original, Vec::<PathBuf>::new()), Err(SharedBindError::NoTargets)));
    #[cfg(unix)]
    {
        let link = f.root.join("root-link");
        std::os::unix::fs::symlink(&f.original, &link).unwrap();
        assert!(matches!(
            SharedRoots::new(&link, &targets),
            Err(SharedBindError::Source(Error::NotDirectory { .. }))
        ));
    }
}

#[test]
fn equal_read_only_roots_remain_distinct_bindings_and_disabled_visitors_never_run() {
    struct Disabled;
    impl Visitor for Disabled {
        const ENABLED: bool = false;
        fn early(&self, _: &mut Names) -> Result<(), CheckError> {
            panic!("disabled early")
        }
        fn late(&self, _: &mut Operations) -> Result<(), CheckError> {
            panic!("disabled late")
        }
    }
    let f = Fixture::new();
    file(&f.original.join("source"), b"source");
    let roots = SharedRoots::new(&f.original, [&f.target, &f.target, &f.original]).unwrap();
    let visitors = [Disabled, Disabled, Disabled];
    let results = roots.inspect_visitor(Path::new(""), &requests(&visitors), Execution::Sequential).unwrap();
    assert_eq!(results.iter().map(|result| result.target).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(results[0].outcome.as_ref().unwrap(), results[1].outcome.as_ref().unwrap());
    assert!(results[2].outcome.as_ref().unwrap().diff().is_empty());
    assert!(!results[2].outcome.as_ref().unwrap().coverage().scoped);
}

#[test]
fn caller_selected_full_plans_share_source_facts_until_the_caller_lowers_them() {
    for &execution in executions() {
        let f = Fixture::new();
        let targets = targets(&f, 2);
        file(&f.original.join("source"), b"source");
        let counted = Counted::default();
        let roots = SharedRoots::bind_using(&f.original, targets, &counted).unwrap();
        let visitors = [NoVisitor, NoVisitor];
        let plans = roots
            .inspect_lowered_using(InspectionAt::RootGated(Path::new("")), &requests(&visitors), execution, &counted, |_, plan| {
                plan
            })
            .unwrap();
        assert_eq!(counted.count(Call::List, &f.original), 1);
        assert_eq!(counted.count(Call::Stat, &f.original.join("source")), 1);
        let source = |index: usize| plans[index].outcome.as_ref().unwrap().operations().entries().get(0).unwrap().source().unwrap();
        assert!(std::ptr::eq(source(0), source(1)));
        assert!(counted.facts.lock().unwrap().iter().all(|facts| facts.upgrade().is_some()));
        for plan in plans {
            let comparison = plan.outcome.unwrap().into_comparison();
            assert_eq!(comparison.diff().files.added, [OsString::from("source")]);
        }
        counted.assert_released();
    }
}

#[test]
fn already_admitted_root_refresh_skips_only_structural_hooks_without_rebinding_or_reinspection() {
    struct DirectoryOnly<'a>(&'a Mutex<Vec<&'static str>>);
    impl Visitor for DirectoryOnly<'_> {
        fn early(&self, names: &mut Names) -> Result<(), CheckError> {
            assert!(!names.is_root(), "accepted structural-root decision replayed");
            assert_eq!(names.dir(), Path::new(""));
            self.0.lock().unwrap().push("early");
            Ok(())
        }
        fn late(&self, operations: &mut Operations) -> Result<(), CheckError> {
            assert!(!operations.is_root(), "accepted structural-root decision replayed");
            assert_eq!(operations.entries().len(), 1);
            self.0.lock().unwrap().push("late");
            Ok(())
        }
    }
    let f = Fixture::new();
    let targets = targets(&f, 2);
    file(&f.original.join("source"), b"source");
    let counted = Counted::default();
    let roots = SharedRoots::bind_using(&f.original, targets.clone(), &counted).unwrap();
    let calls = Mutex::new(Vec::new());
    let visitors = [DirectoryOnly(&calls), DirectoryOnly(&calls)];
    let results = roots
        .inspect_lowered_using(
            InspectionAt::AlreadyAdmitted(Path::new("")),
            &requests(&visitors),
            Execution::Sequential,
            &counted,
            |_, plan| {
                assert!(!plan.operations().is_root());
                plan.into_comparison()
            },
        )
        .unwrap();
    assert!(results.into_iter().all(|result| result.outcome.is_ok()));
    assert_eq!(*calls.lock().unwrap(), ["early", "early", "late", "late"]);
    assert_eq!(counted.count(Call::Root, &f.original), 1);
    assert_eq!(counted.count(Call::List, &f.original), 1);
    assert_eq!(counted.count(Call::Stat, &f.original.join("source")), 1);
    for target in targets {
        assert_eq!(counted.count(Call::Root, &target), 1);
        assert_eq!(counted.count(Call::List, &target), 1);
    }
    counted.assert_released();
}

#[cfg(feature = "parallel")]
#[test]
fn wide_group_metadata_uses_and_joins_the_callers_pool() {
    struct Pooled<'a> {
        counted: &'a Counted,
        workers: Mutex<std::collections::BTreeSet<String>>,
        arrivals: Mutex<usize>,
        changed: std::sync::Condvar,
    }
    impl Acquire for Pooled<'_> {
        fn list(&self, path: &Path) -> Result<Vec<observe::Entry>, Error> {
            self.counted.list(path)
        }
        fn root_metadata(&self, path: &Path) -> Result<Metadata, Error> {
            self.counted.root_metadata(path)
        }
        fn link(&self, path: &Path) -> Result<PathBuf, Error> {
            self.counted.link(path)
        }
        fn metadata(&self, entry: observe::Entry) -> Result<Metadata, Error> {
            let name = std::thread::current().name().unwrap_or("unnamed").to_string();
            assert!(name.starts_with("shared-inspect-"));
            self.workers.lock().unwrap().insert(name);
            let mut arrivals = self.arrivals.lock().unwrap();
            *arrivals += 1;
            self.changed.notify_all();
            let (arrivals, _) = self
                .changed
                .wait_timeout_while(arrivals, std::time::Duration::from_secs(5), |arrivals| *arrivals < 2)
                .unwrap();
            assert!(*arrivals >= 2, "no second caller-pool worker reached metadata");
            drop(arrivals);
            self.counted.metadata(entry)
        }
        fn source_acquired(&self, facts: &Arc<Facts>) {
            self.counted.source_acquired(facts)
        }
    }
    let f = Fixture::new();
    let targets = targets(&f, 2);
    for index in 0..96 {
        let name = format!("file-{index:03}");
        file(&f.original.join(&name), b"same");
        for target in &targets {
            file(&target.join(&name), b"same");
        }
    }
    let counted = Counted::default();
    let pooled = Pooled {
        counted: &counted,
        workers: Mutex::default(),
        arrivals: Mutex::default(),
        changed: std::sync::Condvar::new(),
    };
    let roots = SharedRoots::bind_using(&f.original, targets, &pooled).unwrap();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .thread_name(|index| format!("shared-inspect-{index}"))
        .build()
        .unwrap();
    let visitors = [NoVisitor, NoVisitor];
    let results = pool
        .install(|| roots.inspect_using(Path::new(""), &requests(&visitors), Execution::Parallel, &pooled))
        .unwrap();
    assert!(results.into_iter().all(|result| result.outcome.unwrap().diff().is_empty()));
    assert!(pooled.workers.lock().unwrap().len() >= 2);
    assert_eq!(counted.under(Call::Stat, &f.original), 96);
    counted.assert_released();
    let calls = counted.calls.lock().unwrap().len();
    drop(roots);
    drop(pool);
    assert_eq!(counted.calls.lock().unwrap().len(), calls);
}

#[derive(Clone, Copy, Debug)]
enum SparseMode {
    KindOnly,
    Attributes,
    Link,
    Renew,
    Legacy,
}
struct SparsePolicy {
    mode: SparseMode,
    id: SemanticId,
}
impl SparsePolicy {
    fn new(mode: SparseMode) -> Self {
        Self {
            mode,
            id: SemanticId::new("test.sparse", 1, vec![mode as u8]),
        }
    }
}
impl crate::Policy for SparsePolicy {
    type Context = u8;
    fn identity(&self) -> &SemanticId {
        &self.id
    }
    fn initial_context(&self) -> u8 {
        0
    }
    fn scoped(&self) -> bool {
        false
    }
    fn observation_profile(&self) -> ObservationProfile {
        if matches!(self.mode, SparseMode::Legacy) {
            ObservationProfile::LegacyFull
        } else {
            ObservationProfile::Staged
        }
    }
    fn shape(&self, _: &u8, batch: &mut ShapeChoices<'_, u8>) -> Result<(), CheckError> {
        for mut entry in batch.entries_mut() {
            if !matches!(self.mode, SparseMode::Renew | SparseMode::Legacy) {
                entry.omit_comparison();
                entry.set_action(Action::PreserveTree);
            }
            if matches!(self.mode, SparseMode::Attributes) {
                entry.request(SideDemands {
                    source: Demand {
                        attributes: true,
                        literal_link: false,
                    },
                    target: Demand::NONE,
                });
            }
            if matches!(self.mode, SparseMode::Link) {
                entry.request(SideDemands {
                    source: Demand {
                        attributes: false,
                        literal_link: true,
                    },
                    target: Demand::NONE,
                });
            }
        }
        Ok(())
    }
    fn select(&self, _: &u8, batch: &mut Choices<'_, u8>) -> Result<(), CheckError> {
        for mut entry in batch.entries_mut() {
            if matches!(self.mode, SparseMode::KindOnly) {
                let facts = entry.facts().source.unwrap();
                assert!(matches!(facts.attributes, Available::NotRequested));
                assert!(matches!(facts.literal_link, Available::NotRequested));
            }
            if matches!(self.mode, SparseMode::Renew) && entry.shape().source.kind().is_some_and(Kind::is_leaf) {
                entry.set_action(Action::InstallLeaf);
                entry.set_install(InstallAuthority {
                    intent: InstallIntent::Renew,
                    destination: DestinationGrant::ReplaceLeaf,
                });
            }
        }
        Ok(())
    }
}
fn sparse_requests<'a>(roots: &'a [PathBuf], policies: &'a [SparsePolicy], comparator: &'a StatKey) -> Vec<TargetInspection<'a, SparsePolicy, StatKey>> {
    policies
        .iter()
        .enumerate()
        .map(|(target, policy)| TargetInspection {
            target,
            logical_root: &roots[target],
            physical_directory: Some(&roots[target]),
            context: &7,
            policy,
            comparator,
        })
        .collect()
}
fn admitted_request(path: &Path) -> DirectoryRequest<'_> {
    DirectoryRequest {
        relative: Path::new(""),
        source_directory: Some(path),
        purpose: Purpose::Compare,
        admission: DirectoryAdmission::AlreadyAdmitted,
    }
}

#[cfg(unix)]
#[test]
fn stronger_link_demand_and_full_profile_faults_do_not_poison_kind_only_peer() {
    for mode in [SparseMode::Link, SparseMode::Legacy] {
        let f = Fixture::new();
        let roots = targets(&f, 2);
        std::os::unix::fs::symlink("literal//./missing", f.original.join("link")).unwrap();
        let counted = Counted {
            faults: vec![Fault::Raw(Call::Link, f.original.join("link"), 5)],
            ..Counted::default()
        };
        let policies = [SparsePolicy::new(mode), SparsePolicy::new(SparseMode::KindOnly)];
        let source = SourceSession::new(&f.original);
        let result = inspect_group_using(
            &source,
            admitted_request(&f.original),
            &sparse_requests(&roots, &policies, &StatKey),
            &NoExecutionDemand,
            Execution::Sequential,
            &counted,
            None,
        )
        .unwrap();
        assert_eq!(result[0].outcome.as_ref().unwrap_err().path(), f.original.join("link"));
        let peer = result[1].outcome.as_ref().unwrap();
        assert_eq!(peer.selection().coverage().not_assessed, 1);
        assert!(matches!(peer.facts(SlotId(0)).source.unwrap().literal_link, Available::NotRequested));
        assert_eq!(
            counted.count(Call::Stat, &f.original.join("link")),
            usize::from(!cfg!(feature = "native-dirent") || matches!(mode, SparseMode::Legacy))
        );
        assert_eq!(counted.count(Call::Link, &f.original.join("link")), 1);
    }
}

#[test]
fn unknown_kind_attributes_are_reused_but_opportunistic_facts_stay_masked() {
    let f = Fixture::new();
    let roots = targets(&f, 2);
    file(&f.original.join("leaf"), b"contents");
    let policies = [SparsePolicy::new(SparseMode::Attributes), SparsePolicy::new(SparseMode::KindOnly)];
    let source = SourceSession::new(&f.original);
    let counted = Counted::default();
    let result = inspect_group_using(
        &source,
        admitted_request(&f.original),
        &sparse_requests(&roots, &policies, &StatKey),
        &NoExecutionDemand,
        Execution::Sequential,
        &counted,
        None,
    )
    .unwrap();
    assert!(result.iter().all(|r| r.outcome.is_ok()));
    let a = result[0].outcome.as_ref().unwrap().facts(SlotId(0)).source.unwrap().early;
    let b = result[1].outcome.as_ref().unwrap().facts(SlotId(0)).source.unwrap().early;
    assert_eq!(a, b);
    assert_eq!(a.origin(), FactOrigin::Listing);
    assert_eq!(counted.count(Call::Stat, &f.original.join("leaf")), 1);
    assert!(matches!(
        result[0].outcome.as_ref().unwrap().facts(SlotId(0)).source.unwrap().attributes,
        Available::Known(_)
    ));
    assert!(matches!(
        result[1].outcome.as_ref().unwrap().facts(SlotId(0)).source.unwrap().attributes,
        Available::NotRequested
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn comparator_receives_original_hints_without_unrequested_facts_or_extra_acquisition() {
    struct HintsComparator(SemanticId, Mutex<Vec<(EarlyFacts, EarlyFacts)>>);
    impl Comparator for HintsComparator {
        fn identity(&self) -> &SemanticId {
            &self.0
        }
        fn demand(&self, _: Shape) -> SideDemands {
            SideDemands::default()
        }
        fn compare(&self, input: ComparisonInput<'_>) -> Result<Comparison, CheckError> {
            let s = input.facts.source.unwrap();
            let t = input.facts.target.unwrap();
            assert!(matches!(s.attributes, Available::NotRequested));
            assert!(matches!(t.literal_link, Available::NotRequested));
            self.1.lock().unwrap().push((s.early, t.early));
            Ok(Comparison::Equal)
        }
    }
    let f = Fixture::new();
    file(&f.original.join("leaf"), b"source");
    file(&f.target.join("leaf"), b"target");
    let comparator = HintsComparator(SemanticId::new("test.hints", 1, vec![]), Mutex::new(vec![]));
    let counted = Counted::default();
    let source = SourceSession::new(&f.original);
    let result = inspect_group_using(
        &source,
        admitted_request(&f.original),
        &[TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(&f.target),
            context: &(),
            policy: &Mirror,
            comparator: &comparator,
        }],
        &NoExecutionDemand,
        Execution::Sequential,
        &counted,
        None,
    )
    .unwrap()
    .pop()
    .unwrap()
    .outcome
    .unwrap();
    let captured = comparator.1.lock().unwrap();
    let facts = result.facts(SlotId(0));
    assert_eq!(captured.as_slice(), &[(facts.source.unwrap().early, facts.target.unwrap().early)]);
    assert_eq!(captured[0].0.origin(), FactOrigin::Listing);
    assert_eq!(captured[0].1.origin(), FactOrigin::Listing);
    assert_eq!(counted.count(Call::List, &f.original), 1);
    assert_eq!(counted.count(Call::List, &f.target), 1);
    assert_eq!(
        counted.under(Call::Stat, &f.root),
        if cfg!(all(unix, not(feature = "native-dirent"))) { 2 } else { 0 }
    );
    assert_eq!(counted.under(Call::Link, &f.root), 0);
}

#[test]
fn legacy_full_preparation_keeps_original_listing_hints_and_metadata() {
    let f = Fixture::new();
    file(&f.original.join("leaf"), b"source");
    let counted = Counted::default();
    let source = SourceSession::new(&f.original);
    let prepared = inspect_group_using(
        &source,
        admitted_request(&f.original),
        &[TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(&f.target),
            context: &(),
            policy: &FullVisitor(NoVisitor),
            comparator: &StatKey,
        }],
        &NoExecutionDemand,
        Execution::Sequential,
        &counted,
        None,
    )
    .unwrap()
    .pop()
    .unwrap()
    .outcome
    .unwrap();
    let facts = prepared.facts(SlotId(0)).source.unwrap();
    assert_eq!(facts.early.origin(), FactOrigin::Listing);
    assert_eq!(facts.origin, FactOrigin::AcquiredMetadata);
    assert!(matches!(facts.attributes, Available::Known(_)));
    let plan = prepared.into_full_plan().unwrap();
    assert!(plan.operations().entries().get(0).unwrap().source().is_some());
    assert_eq!(counted.count(Call::Stat, &f.original.join("leaf")), 1);
    assert_eq!(counted.under(Call::Link, &f.root), 0);
}

#[cfg(feature = "native-dirent")]
#[test]
fn failed_attributes_do_not_poison_a_known_listing_kind() {
    let f = Fixture::new();
    let roots = targets(&f, 2);
    file(&f.original.join("leaf"), b"contents");
    let policies = [SparsePolicy::new(SparseMode::Attributes), SparsePolicy::new(SparseMode::KindOnly)];
    let counted = Counted {
        faults: vec![Fault::Raw(Call::Stat, f.original.join("leaf"), 5)],
        ..Counted::default()
    };
    let result = inspect_group_using(
        &SourceSession::new(&f.original),
        admitted_request(&f.original),
        &sparse_requests(&roots, &policies, &StatKey),
        &NoExecutionDemand,
        Execution::Sequential,
        &counted,
        None,
    )
    .unwrap();
    assert!(result[0].outcome.is_err());
    assert!(result[1].outcome.is_ok());
}

#[test]
fn equal_renewal_and_distinct_comparator_meanings_use_real_observation() {
    let f = Fixture::new();
    file(&f.original.join("leaf"), b"same");
    file(&f.target.join("leaf"), b"same");
    let source_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
    let target_time = source_time + std::time::Duration::from_secs(1);
    fs::File::open(f.original.join("leaf")).unwrap().set_modified(source_time).unwrap();
    fs::File::open(f.target.join("leaf")).unwrap().set_modified(target_time).unwrap();
    let source = SourceSession::new(&f.original);
    let policy = SparsePolicy::new(SparseMode::Renew);
    let run = |comparator: &dyn Comparator| {
        struct Borrowed<'a>(&'a dyn Comparator);
        impl Comparator for Borrowed<'_> {
            fn identity(&self) -> &SemanticId {
                self.0.identity()
            }
            fn demand(&self, shape: Shape) -> SideDemands {
                self.0.demand(shape)
            }
            fn compare(&self, input: ComparisonInput<'_>) -> Result<crate::Comparison, CheckError> {
                self.0.compare(input)
            }
        }
        let comparator = Borrowed(comparator);
        inspect_group(
            &source,
            admitted_request(&f.original),
            &[TargetInspection {
                target: 0,
                logical_root: &f.target,
                physical_directory: Some(&f.target),
                context: &7,
                policy: &policy,
                comparator: &comparator,
            }],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap()
        .pop()
        .unwrap()
        .outcome
        .unwrap()
    };
    let strict = run(&StatKey);
    let size = run(&SizeAndLink);
    assert_eq!(strict.selection().coverage().different, 1);
    assert_eq!(size.selection().coverage().equal, 1);
    assert!(size.selection().diff().is_empty());
    assert!(size.selection().coverage().is_clean());
    assert_eq!(size.selection().coverage().application_need, ApplicationNeed::LocalOrOpaque);
    assert_ne!(strict.selection().comparator(), size.selection().comparator());
}

#[test]
fn root_derived_context_and_child_context_are_owned_and_validated() {
    struct ContextPolicy(SemanticId);
    impl crate::Policy for ContextPolicy {
        type Context = u8;
        fn identity(&self) -> &SemanticId {
            &self.0
        }
        fn initial_context(&self) -> u8 {
            0
        }
        fn validate_context(&self, site: ContextSite<'_>, context: &u8) -> Result<(), CheckError> {
            if *context > 7 {
                return Err("unknown context".into());
            }
            if *context == 0 && !site.structural_root {
                return Err("initial input belongs only to root admission".into());
            }
            if site.role == Some(InteriorRole::TargetOnly) {
                assert_eq!(*context, 7);
            }
            Ok(())
        }
        fn names(&self, context: &u8, names: &mut Names) -> Result<(), CheckError> {
            assert_eq!(*context, if names.is_root() { 0 } else { 7 });
            Ok(())
        }
        fn shape(&self, _: &u8, batch: &mut ShapeChoices<'_, u8>) -> Result<(), CheckError> {
            if batch.info().structural_root {
                let root = batch.entries_mut().next().unwrap();
                assert_eq!(root.source_early().unwrap().origin(), FactOrigin::RootMetadata);
                assert_eq!(root.target_early().unwrap().origin(), FactOrigin::RootMetadata);
            }
            Ok(())
        }
        fn select(&self, context: &u8, batch: &mut Choices<'_, u8>) -> Result<(), CheckError> {
            let root = batch.info().structural_root;
            for mut entry in batch.entries_mut() {
                if root {
                    assert_eq!(entry.facts().source.unwrap().early.origin(), FactOrigin::RootMetadata);
                    assert_eq!(entry.facts().target.unwrap().early.origin(), FactOrigin::RootMetadata);
                    assert_eq!(*context, 0);
                    entry.set_interior(Interior {
                        role: InteriorRole::Paired,
                        context: 7,
                        input: InteriorInput::PhysicalDirectory,
                    });
                } else {
                    assert_eq!(*context, 7);
                }
            }
            Ok(())
        }
    }
    let f = Fixture::new();
    f.both_dir("paired");
    fs::create_dir(f.target.join("stale")).unwrap();
    let policy = ContextPolicy(SemanticId::new("context", 1, vec![]));
    let result = inspect_group(
        &SourceSession::new(&f.original),
        DirectoryRequest {
            admission: DirectoryAdmission::RootGated,
            ..admitted_request(&f.original)
        },
        &[TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(&f.target),
            context: &0,
            policy: &policy,
            comparator: &StatKey,
        }],
        &NoExecutionDemand,
        &InspectionEpoch::new(),
        Execution::Sequential,
    )
    .unwrap()
    .pop()
    .unwrap()
    .outcome
    .unwrap();
    assert_eq!(result.selection().input_context(), &7);
    let children: Vec<_> = result
        .selection()
        .paired_children()
        .map(|e| (e.name().to_owned(), e.interior.as_ref().unwrap().context))
        .collect();
    assert_eq!(children, [(OsString::from("paired"), 7)]);
    let stale = result.selection().entry(SlotId(1));
    assert_eq!(stale.interior.as_ref().unwrap().role, InteriorRole::TargetOnly);
    assert_eq!(stale.interior.as_ref().unwrap().context, 7);
}

#[cfg(unix)]
#[test]
fn full_profile_earlier_readlink_precedes_later_kind_failure() {
    for &execution in executions() {
        let f = Fixture::new();
        std::os::unix::fs::symlink("missing", f.original.join("a-link")).unwrap();
        file(&f.original.join("z-leaf"), b"later");
        let counted = Counted {
            faults: vec![
                Fault::Raw(Call::Link, f.original.join("a-link"), 5),
                Fault::Raw(Call::Stat, f.original.join("z-leaf"), 13),
            ],
            ..Counted::default()
        };
        let roots = SharedRoots::bind_using(&f.original, vec![f.target.clone()], &counted).unwrap();
        let result = roots
            .inspect_using(
                Path::new(""),
                &[TargetVisitor {
                    target: 0,
                    visitor: &NoVisitor,
                }],
                execution,
                &counted,
            )
            .unwrap();
        assert_eq!(result[0].outcome.as_ref().unwrap_err().path(), f.original.join("a-link"));
        assert_eq!(io_cause(result[0].outcome.as_ref().unwrap_err()).raw_os_error(), Some(5));
    }
}

#[test]
fn full_profile_earlier_comparison_error_precedes_later_acquisition_failure() {
    for &execution in executions() {
        let f = Fixture::new();
        f.both_file("a-leaf", b"same");
        file(&f.original.join("z-leaf"), b"later");
        for index in 0..80 {
            f.both_file(format!("m-{index:03}"), b"same");
        }
        let counted = Counted {
            faults: vec![
                Fault::Raw(Call::Compare, f.original.join("a-leaf"), 5),
                Fault::Raw(Call::Stat, f.original.join("z-leaf"), 13),
            ],
            ..Counted::default()
        };
        let roots = SharedRoots::bind_using(&f.original, vec![f.target.clone()], &counted).unwrap();
        let result = roots
            .inspect_using(
                Path::new(""),
                &[TargetVisitor {
                    target: 0,
                    visitor: &NoVisitor,
                }],
                execution,
                &counted,
            )
            .unwrap();
        assert_eq!(result[0].outcome.as_ref().unwrap_err().path(), f.original.join("a-leaf"));
        assert_eq!(io_cause(result[0].outcome.as_ref().unwrap_err()).raw_os_error(), Some(5));
    }
}

#[test]
fn execution_facts_are_finite_reuse_kind_metadata_and_gate_whole_publication() {
    struct InstallationFacts;
    impl ExecutionDemand for InstallationFacts {
        fn for_entry<C>(&self, entry: EntrySelectionRef<'_, C>) -> SideDemands {
            if entry.action == Action::InstallLeaf {
                SideDemands {
                    source: Demand {
                        attributes: true,
                        literal_link: false,
                    },
                    target: Demand::NONE,
                }
            } else {
                SideDemands::default()
            }
        }
    }
    let f = Fixture::new();
    file(&f.original.join("a"), b"source");
    file(&f.original.join("z"), b"source");
    let source = SourceSession::new(&f.original);
    let lane = || TargetInspection {
        target: 0,
        logical_root: &f.target,
        physical_directory: Some(f.target.as_path()),
        context: &(),
        policy: &Mirror,
        comparator: &StatKey,
    };
    let counted = Counted::default();
    let result = inspect_group_using(
        &source,
        admitted_request(&f.original),
        &[lane()],
        &InstallationFacts,
        Execution::Sequential,
        &counted,
        None,
    )
    .unwrap()
    .pop()
    .unwrap()
    .outcome
    .unwrap();
    for index in 0..2 {
        assert!(matches!(result.facts(SlotId(index)).source.unwrap().attributes, Available::Known(_)));
    }
    assert_eq!(counted.count(Call::Stat, &f.original.join("a")), 1);
    assert_eq!(counted.count(Call::Stat, &f.original.join("z")), 1);
    let counted = Counted {
        faults: vec![Fault::Raw(Call::Stat, f.original.join("z"), 5)],
        ..Counted::default()
    };
    // A new source phase must not reuse the successful preceding observation.
    let source = SourceSession::new(&f.original);
    let result = inspect_group_using(
        &source,
        admitted_request(&f.original),
        &[lane()],
        &InstallationFacts,
        Execution::Sequential,
        &counted,
        None,
    )
    .unwrap()
    .pop()
    .unwrap()
    .outcome;
    assert_eq!(result.unwrap_err().path(), f.original.join("z"));
    assert!(fs::read_dir(&f.target).unwrap().next().is_none());
}

#[test]
fn source_cache_preserves_original_hints_masks_acquired_attributes_and_bounded_release() {
    struct Hinted {
        inner: SparsePolicy,
        hints: Arc<Mutex<Vec<EarlyFacts>>>,
    }
    impl crate::Policy for Hinted {
        type Context = u8;
        fn identity(&self) -> &SemanticId {
            self.inner.identity()
        }
        fn initial_context(&self) -> u8 {
            7
        }
        fn names(&self, _: &u8, names: &mut Names) -> Result<(), CheckError> {
            self.hints.lock().unwrap().push(*names.entries()[0].source().unwrap());
            Ok(())
        }
        fn shape(&self, c: &u8, b: &mut ShapeChoices<'_, u8>) -> Result<(), CheckError> {
            let original = *self.hints.lock().unwrap().last().unwrap();
            for choice in b.entries_mut() {
                assert_eq!(choice.source_early(), Some(original));
                assert_eq!(choice.target_early(), None);
                assert_eq!(choice.shape().source, SourceObservation::Present(Kind::File));
            }
            self.inner.shape(c, b)
        }
        fn select(&self, c: &u8, b: &mut Choices<'_, u8>) -> Result<(), CheckError> {
            let original = *self.hints.lock().unwrap().last().unwrap();
            for choice in b.entries_mut() {
                assert_eq!(choice.facts().source.unwrap().early, original);
                assert!(choice.facts().target.is_none());
            }
            self.inner.select(c, b)
        }
    }
    let f = Fixture::new();
    file(&f.original.join("leaf"), b"actual retained attributes");
    let source = SourceSession::new(&f.original);
    let counted = Counted::default();
    let hints = Arc::new(Mutex::new(Vec::new()));
    let run = |mode| {
        let policy = Hinted {
            inner: SparsePolicy::new(mode),
            hints: hints.clone(),
        };
        inspect_group_using(
            &source,
            admitted_request(&f.original),
            &[TargetInspection {
                target: 0,
                logical_root: &f.target,
                physical_directory: Some(&f.target),
                context: &7,
                policy: &policy,
                comparator: &StatKey,
            }],
            &NoExecutionDemand,
            Execution::Sequential,
            &counted,
            None,
        )
        .unwrap()
        .pop()
        .unwrap()
        .outcome
        .unwrap()
    };
    let first = run(SparseMode::KindOnly);
    let early = first.facts(SlotId(0)).source.unwrap().early;
    assert_eq!(early, hints.lock().unwrap()[0]);
    #[cfg(unix)]
    assert_eq!(
        early.inode(),
        Some(std::os::unix::fs::MetadataExt::ino(&fs::symlink_metadata(f.original.join("leaf")).unwrap()))
    );
    #[cfg(all(unix, not(feature = "native-dirent")))]
    assert_eq!(early.kind(), FileKind::Unknown);
    drop(first);
    let acquired = run(SparseMode::Attributes);
    let weak = Arc::downgrade(acquired.facts[0].source.as_ref().unwrap().attributes.as_ref().unwrap());
    drop(acquired);
    drop(run(SparseMode::KindOnly));
    drop(run(SparseMode::Attributes));
    assert_eq!(counted.count(Call::List, &f.original), 1);
    assert_eq!(counted.under(Call::Link, &f.root), 0);
    assert_eq!(
        counted.count(Call::Stat, &f.original.join("leaf")),
        1,
        "a later demand uses its admitted path, then retains that actual result"
    );
    let hints = hints.lock().unwrap();
    assert_eq!(hints.len(), 4);
    assert!(hints.iter().all(|h| *h == hints[0]));
    assert_eq!(hints[0].origin(), FactOrigin::Listing);
    drop(hints);
    let diagnostics = source.diagnostics();
    assert_eq!(diagnostics.paired.listings, 1);
    assert_eq!(diagnostics.paired.cache_hits, 3);
    assert_eq!(diagnostics.paired.metadata_acquisitions, 1);
    assert!(diagnostics.retained_charged_capacity > std::mem::size_of::<Metadata>());
    assert!(weak.upgrade().is_some());
    source.set_cache_limits(SourceCacheLimits {
        batches: 0,
        charged_capacity: 0,
    });
    assert_eq!(source.diagnostics().retained_charged_capacity, 0);
    assert!(weak.upgrade().is_none());
    drop(run(SparseMode::Attributes));
    drop(run(SparseMode::Attributes));
    assert_eq!(counted.count(Call::List, &f.original), 3);
    assert_eq!(counted.count(Call::Stat, &f.original.join("leaf")), 3);
    assert_eq!(source.diagnostics().retained_batches, 0);
}

#[cfg(unix)]
#[test]
fn cached_source_optional_failures_are_call_local_original_causes_and_retry_only_the_missing_fact() {
    let f = Fixture::new();
    let roots = targets(&f, 2);
    std::os::unix::fs::symlink("literal//./missing", f.original.join("link")).unwrap();
    let source = SourceSession::new(&f.original);
    let policies = [SparsePolicy::new(SparseMode::Link), SparsePolicy::new(SparseMode::KindOnly)];
    let counted = Counted {
        faults: vec![Fault::Custom(Call::Link, f.original.join("link"), Arc::new(Marker))],
        ..Default::default()
    };
    let results = inspect_group_using(
        &source,
        admitted_request(&f.original),
        &sparse_requests(&roots, &policies, &StatKey),
        &NoExecutionDemand,
        Execution::Sequential,
        &counted,
        None,
    )
    .unwrap();
    let error = results[0].outcome.as_ref().unwrap_err();
    let weak = Arc::downgrade(error);
    assert!(io_cause(error).get_ref().unwrap().downcast_ref::<Arc<Marker>>().is_some());
    assert!(results[1].outcome.is_ok());
    drop(results);
    assert!(weak.upgrade().is_none(), "retained observations must not own executable errors");
    let good = Counted::default();
    let results = inspect_group_using(
        &source,
        admitted_request(&f.original),
        &sparse_requests(&roots, &policies, &StatKey),
        &NoExecutionDemand,
        Execution::Sequential,
        &good,
        None,
    )
    .unwrap();
    assert!(results.iter().all(|r| r.outcome.is_ok()));
    assert_eq!(good.count(Call::List, &f.original), 0);
    assert_eq!(good.count(Call::Link, &f.original.join("link")), 1);
    assert!(matches!(
        results[1].outcome.as_ref().unwrap().facts(SlotId(0)).source.unwrap().literal_link,
        Available::NotRequested
    ));
    assert_eq!(source.diagnostics().paired.link_acquisitions, 2);
}

#[cfg(unix)]
#[test]
fn a_retained_listing_never_bypasses_fresh_source_route_admission() {
    let f = Fixture::new();
    fs::create_dir(f.original.join("q")).unwrap();
    file(&f.original.join("q/leaf"), b"good source");
    let source = SourceSession::new(&f.original);
    let policy = SparsePolicy::new(SparseMode::Attributes);
    let run = || {
        inspect_group(
            &source,
            DirectoryRequest {
                relative: Path::new("q"),
                source_directory: Some(&f.original.join("q")),
                purpose: Purpose::Copy,
                admission: DirectoryAdmission::AlreadyAdmitted,
            },
            &[TargetInspection {
                target: 0,
                logical_root: &f.target,
                physical_directory: None,
                context: &7,
                policy: &policy,
                comparator: &StatKey,
            }],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap()
        .pop()
        .unwrap()
        .outcome
    };
    assert!(run().is_ok());
    fs::rename(f.original.join("q"), f.original.join("old-q")).unwrap();
    std::os::unix::fs::symlink("old-q", f.original.join("q")).unwrap();
    assert!(matches!(run().unwrap_err().as_ref(), Error::NotDirectory { .. }));
    assert_eq!(source.diagnostics().paired.cache_hits, 0);
    assert_eq!(source.diagnostics().paired.listings, 1);
}

#[test]
fn comparison_gaps_are_explicit_and_default_mirror_cannot_silently_keep_them() {
    struct Outcome {
        id: SemanticId,
        result: crate::Comparison,
    }
    impl Comparator for Outcome {
        fn identity(&self) -> &SemanticId {
            &self.id
        }
        fn demand(&self, _: Shape) -> SideDemands {
            SideDemands::default()
        }
        fn compare(&self, _: ComparisonInput<'_>) -> Result<crate::Comparison, CheckError> {
            Ok(self.result)
        }
    }
    let f = Fixture::new();
    f.both_file("leaf", b"same");
    let source = SourceSession::new(&f.original);
    for outcome in [
        crate::Comparison::Unsupported { code: 41 },
        crate::Comparison::Unresolved { code: 42 },
        crate::Comparison::NotAssessed,
    ] {
        let comparator = Outcome {
            id: SemanticId::new("test.outcome", 1, vec![]),
            result: outcome,
        };
        let mirror = TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(f.target.as_path()),
            context: &(),
            policy: &Mirror,
            comparator: &comparator,
        };
        assert!(
            inspect_group(
                &source,
                admitted_request(&f.original),
                &[mirror],
                &NoExecutionDemand,
                &InspectionEpoch::new(),
                Execution::Sequential
            )
            .unwrap()
            .pop()
            .unwrap()
            .outcome
            .is_err()
        );
        let renewal = SparsePolicy::new(SparseMode::Renew);
        let lane = TargetInspection {
            target: 0,
            logical_root: &f.target,
            physical_directory: Some(f.target.as_path()),
            context: &7,
            policy: &renewal,
            comparator: &comparator,
        };
        let result = inspect_group(
            &source,
            admitted_request(&f.original),
            &[lane],
            &NoExecutionDemand,
            &InspectionEpoch::new(),
            Execution::Sequential,
        )
        .unwrap()
        .pop()
        .unwrap()
        .outcome;
        if outcome == crate::Comparison::NotAssessed {
            assert!(result.is_err());
        } else {
            let result = result.unwrap();
            assert_eq!(result.selection().entry(SlotId(0)).comparison, outcome);
            assert!(!result.selection().coverage().is_clean());
            assert!(result.selection().diff().is_empty());
        }
    }
}

#[test]
fn saved_selection_survives_without_pinning_acquired_facts() {
    let f = Fixture::new();
    file(&f.original.join("leaf"), b"source");
    let counted = Counted::default();
    let roots = SharedRoots::bind_using(&f.original, vec![f.target.clone()], &counted).unwrap();
    let plans = roots
        .inspect_lowered_using(
            InspectionAt::AlreadyAdmitted(Path::new("")),
            &[TargetVisitor {
                target: 0,
                visitor: &NoVisitor,
            }],
            Execution::Sequential,
            &counted,
            |_, plan| plan,
        )
        .unwrap();
    let saved = Arc::clone(plans[0].outcome.as_ref().unwrap().selection());
    assert!(counted.facts.lock().unwrap().iter().all(|f| f.upgrade().is_some()));
    drop(plans);
    counted.assert_released();
    assert_eq!(saved.entry(SlotId(0)).name(), "leaf");
}
