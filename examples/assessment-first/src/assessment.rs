//! Consumer-owned counts, descent and postorder output. Native paths stay native.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::Result;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sides {
    Both,
    SourceOnly,
    TargetOnly,
}

impl Sides {
    pub(crate) fn from_presence(source: bool, target: bool) -> Option<Self> {
        match (source, target) {
            (true, true) => Some(Self::Both),
            (true, false) => Some(Self::SourceOnly),
            (false, true) => Some(Self::TargetOnly),
            (false, false) => None,
        }
    }

    pub(crate) fn has_source(self) -> bool {
        self != Self::TargetOnly
    }

    pub(crate) fn has_target(self) -> bool {
        self != Self::SourceOnly
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Counts {
    pub equal: u64,
    pub changed: u64,
    pub source_only: u64,
    pub target_only: u64,
}

impl Counts {
    fn fold(&mut self, other: Self) {
        self.equal += other.equal;
        self.changed += other.changed;
        self.source_only += other.source_only;
        self.target_only += other.target_only;
    }
}

/// A union-slot count excludes the containing directory itself. A paired
/// directory or a type collision is one slot, and each observed child counts
/// independently. Complete means no scheduled interior was omitted.
#[derive(Debug, Eq, PartialEq)]
pub struct DirectoryResult {
    pub target: usize,
    pub relative: PathBuf,
    pub sides: Sides,
    pub descendants: Counts,
    pub omitted_interiors: u64,
}

impl DirectoryResult {
    pub fn is_complete(&self) -> bool {
        self.omitted_interiors == 0
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Lane {
    pub(crate) target: usize,
    pub(crate) sides: Sides,
}

#[derive(Default)]
pub(crate) struct Batch {
    pub(crate) counts: Counts,
    pub(crate) children: Vec<(OsString, Sides)>,
}

impl Batch {
    pub(crate) fn observe(&mut self, name: &std::ffi::OsStr, presence: Sides, changed: bool, directories: Option<Sides>) {
        *match presence {
            Sides::Both if changed => &mut self.counts.changed,
            Sides::Both => &mut self.counts.equal,
            Sides::SourceOnly => &mut self.counts.source_only,
            Sides::TargetOnly => &mut self.counts.target_only,
        } += 1;
        if let Some(sides) = directories {
            self.children.push((name.to_owned(), sides));
        }
    }
}

/// Small in-process demonstration, with one recursive owner and no filesystem
/// API of its own. Children are grouped by native name and include only lanes
/// whose parent observed a directory side. Errors leave the emitted prefix;
/// an unfinished ancestor cannot report a complete result.
pub(crate) fn assess(
    targets: usize,
    inspect: impl FnMut(&Path, &[Lane]) -> Result<Vec<Batch>>,
    descend: impl Fn(usize, &Path, Sides) -> bool,
    emit: impl FnMut(DirectoryResult),
) -> Result<()> {
    if targets == 0 {
        return Err("assessment needs at least one destination".into());
    }
    let lanes: Vec<_> = (0..targets).map(|target| Lane { target, sides: Sides::Both }).collect();
    Visit { inspect, descend, emit }.directory(Path::new(""), &lanes)?;
    Ok(())
}

struct Visit<I, D, E> {
    inspect: I,
    descend: D,
    emit: E,
}

impl<I, D, E> Visit<I, D, E>
where
    I: FnMut(&Path, &[Lane]) -> Result<Vec<Batch>>,
    D: Fn(usize, &Path, Sides) -> bool,
    E: FnMut(DirectoryResult),
{
    fn directory(&mut self, relative: &Path, lanes: &[Lane]) -> Result<Vec<(Counts, u64)>> {
        let mut children = BTreeMap::<OsString, Vec<(usize, Lane)>>::new();
        let mut totals = Vec::with_capacity(lanes.len());
        let batches = (self.inspect)(relative, lanes)?;
        assert_eq!(batches.len(), lanes.len(), "inspect returns one batch per lane in order");

        for (parent, (lane, batch)) in lanes.iter().zip(batches).enumerate() {
            let mut omitted = 0;
            for (name, sides) in batch.children {
                if (self.descend)(lane.target, &relative.join(&name), sides) {
                    children.entry(name).or_default().push((parent, Lane { sides, ..*lane }));
                } else {
                    omitted += 1;
                }
            }
            totals.push((batch.counts, omitted));
        }
        for (name, members) in children {
            let child_lanes: Vec<_> = members.iter().map(|(_, lane)| *lane).collect();
            let returned = self.directory(&relative.join(name), &child_lanes)?;
            for ((parent, _), (counts, omitted)) in members.into_iter().zip(returned) {
                totals[parent].0.fold(counts);
                totals[parent].1 += omitted;
            }
        }
        for (lane, &(descendants, omitted_interiors)) in lanes.iter().zip(&totals) {
            (self.emit)(DirectoryResult {
                target: lane.target,
                relative: relative.to_owned(),
                sides: lane.sides,
                descendants,
                omitted_interiors,
            });
        }
        Ok(totals)
    }
}
