//! Independent standard-library logical/stat/link oracle. No production comparator.
//! FIEMAP/address-domain reference integration is deliberately a separate next stage.
use crate::Result;
use crate::mutation::{DestinationPlan, Operation};
use crate::payload::BUFFER_BYTES;
use crate::plan::{Entry, EntryKind};
use crate::spec::MutationClass;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

#[derive(Clone, Debug)]
pub enum Patch {
    Xor(u64, u8),
    Append(u64, u8),
}
#[derive(Clone, Debug)]
pub struct Expected {
    pub entry: Entry,
    pub patches: Vec<Patch>,
}
impl Expected {
    pub fn render(&self, offset: u64, out: &mut [u8]) -> Result<()> {
        self.entry
            .payload()
            .ok_or("not a regular-file recipe")?
            .render(offset, out);
        for patch in &self.patches {
            match patch {
                Patch::Xor(at, mask) if *at >= offset && *at - offset < out.len() as u64 => {
                    out[(*at - offset) as usize] ^= mask
                }
                Patch::Append(start, byte) => {
                    let begin = start.saturating_sub(offset).min(out.len() as u64) as usize;
                    out[begin..].fill(*byte);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub fn source_entries(entries: &[Entry]) -> BTreeMap<String, Expected> {
    entries
        .iter()
        .map(|e| {
            (
                e.path.clone(),
                Expected {
                    entry: e.clone(),
                    patches: Vec::new(),
                },
            )
        })
        .collect()
}

pub fn expected_entries(
    entries: &[Entry],
    destination: &DestinationPlan,
    skipped: &BTreeSet<String>,
) -> Result<BTreeMap<String, Expected>> {
    let mut out = source_entries(entries);
    for mutation in &destination.mutations {
        if skipped.contains(&mutation.id) {
            continue;
        }
        match &mutation.op {
            Operation::Add { entry } => {
                out.insert(
                    entry.path.clone(),
                    Expected {
                        entry: entry.clone(),
                        patches: Vec::new(),
                    },
                );
            }
            Operation::Remove => {
                out.remove(&mutation.path);
                let prefix = format!("{}/", mutation.path);
                let keys: Vec<_> = out
                    .range(prefix.clone()..)
                    .take_while(|(path, _)| path.starts_with(&prefix))
                    .map(|(path, _)| path.clone())
                    .collect();
                for key in keys {
                    out.remove(&key);
                }
            }
            Operation::Rename { to } => {
                let prefix = format!("{}/", mutation.path);
                let mut keys = vec![mutation.path.clone()];
                keys.extend(
                    out.range(prefix.clone()..)
                        .take_while(|(path, _)| path.starts_with(&prefix))
                        .map(|(path, _)| path.clone()),
                );
                for key in keys {
                    let mut value = out.remove(&key).unwrap();
                    let path = format!("{to}{}", &key[mutation.path.len()..]);
                    value.entry.path = path.clone();
                    if out.insert(path, value).is_some() {
                        return Err("rename collision".into());
                    }
                }
            }
            op => {
                let e = out
                    .get_mut(&mutation.path)
                    .ok_or("mutation source absent")?;
                match op {
                    Operation::Xor { offset, mask } => e.patches.push(Patch::Xor(*offset, *mask)),
                    Operation::Resize {
                        new_size,
                        append_byte,
                    } => {
                        let EntryKind::File { size, payload } = &mut e.entry.entry else {
                            return Err("resize non-file".into());
                        };
                        if new_size > size {
                            e.patches.push(Patch::Append(*size, *append_byte));
                        }
                        *size = *new_size;
                        payload.common_header_bytes = payload.common_header_bytes.min(*size);
                        payload.written.retain(|r| r.offset < *size);
                        for r in &mut payload.written {
                            r.length = r.length.min(*size - r.offset);
                        }
                    }
                    Operation::Mtime { seconds } => e.entry.mtime_seconds = *seconds,
                    Operation::Mode { mode } => e.entry.mode = *mode,
                    Operation::TypeToLink { target } => {
                        e.entry.entry = EntryKind::Link {
                            target: target.clone(),
                        };
                        e.entry.mode = 0o777;
                    }
                    Operation::LinkTarget { target } => {
                        e.entry.entry = EntryKind::Link {
                            target: target.clone(),
                        }
                    }
                    Operation::Cow {
                        xor: Some((offset, mask)),
                        ..
                    } => e.patches.push(Patch::Xor(*offset, *mask)),
                    Operation::EqualIndependent
                    | Operation::Cow { .. }
                    | Operation::HolePunch { .. }
                    | Operation::HoleFill { .. } => {}
                    _ => unreachable!(),
                }
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub path: String,
    pub kind: String,
    pub device: u64,
    pub inode: u64,
    pub size: u64,
    pub mode: u32,
    pub mtime_seconds: i64,
    pub mtime_nanoseconds: i64,
    pub allocated_512_blocks: u64,
    pub atime_seconds: i64,
    pub atime_nanoseconds: i64,
    pub ctime_seconds: i64,
    pub ctime_nanoseconds: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Inventory {
    pub totals: ObservedTotals,
    pub bindings: Vec<Binding>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ObservedTotals {
    pub files: u64,
    pub directories: u64,
    pub links: u64,
    pub max_depth: u32,
    pub logical_bytes: u64,
    pub allocated_bytes: u64,
}

pub fn enumerate(root: &Path) -> Result<BTreeMap<String, Binding>> {
    fn visit(root: &Path, relative: &str, out: &mut BTreeMap<String, Binding>) -> Result<()> {
        let path = root.join(relative);
        let m = fs::symlink_metadata(&path)?;
        let kind = if m.is_file() {
            "file"
        } else if m.is_dir() {
            "directory"
        } else if m.is_symlink() {
            "link"
        } else {
            return Err(format!("special fixture object at {}", path.display()).into());
        };
        out.insert(
            relative.into(),
            Binding {
                path: relative.into(),
                kind: kind.into(),
                device: m.dev(),
                inode: m.ino(),
                size: if m.is_dir() { 0 } else { m.size() },
                mode: m.mode() & 0o777,
                mtime_seconds: m.mtime(),
                mtime_nanoseconds: m.mtime_nsec(),
                allocated_512_blocks: m.blocks(),
                atime_seconds: m.atime(),
                atime_nanoseconds: m.atime_nsec(),
                ctime_seconds: m.ctime(),
                ctime_nanoseconds: m.ctime_nsec(),
            },
        );
        if m.is_dir() {
            let mut names = fs::read_dir(&path)?
                .map(|e| Ok(e?.file_name()))
                .collect::<std::io::Result<Vec<_>>>()?;
            names.sort();
            for name in names {
                let name = name.to_str().ok_or("non-UTF8 fixture entry")?;
                if !crate::spec::valid_component(name) {
                    return Err("unsafe/administrative fixture entry".into());
                }
                visit(root, &crate::plan::join(relative, name), out)?;
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    visit(root, "", &mut out)?;
    Ok(out)
}

fn open_regular(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)?;
    let before = fs::symlink_metadata(path)?;
    let opened = file.metadata()?;
    if !opened.is_file()
        || before.dev() != opened.dev()
        || before.ino() != opened.ino()
        || before.size() != opened.size()
        || before.mtime() != opened.mtime()
        || before.mtime_nsec() != opened.mtime_nsec()
    {
        return Err(format!("changed/nonregular oracle object: {}", path.display()).into());
    }
    Ok(file)
}

fn check_stable(file: &File, path: &Path, before: &std::fs::Metadata) -> Result<()> {
    let after = file.metadata()?;
    let name = fs::symlink_metadata(path)?;
    if [after, name].iter().any(|m| {
        !m.is_file()
            || m.dev() != before.dev()
            || m.ino() != before.ino()
            || m.len() != before.len()
            || m.mtime() != before.mtime()
            || m.mtime_nsec() != before.mtime_nsec()
            || m.ctime() != before.ctime()
            || m.ctime_nsec() != before.ctime_nsec()
    }) {
        return Err(format!("oracle object changed during read: {}", path.display()).into());
    }
    Ok(())
}

pub fn exact_recipe(path: &Path, expected: &Expected) -> Result<()> {
    let mut file = open_regular(path)?;
    let before = file.metadata()?;
    let size = expected.entry.size().ok_or("not a file recipe")?;
    if before.len() != size {
        return Err(format!("recipe length mismatch: {}", path.display()).into());
    }
    let mut actual = vec![0; BUFFER_BYTES];
    let mut wanted = vec![0; BUFFER_BYTES];
    let mut at = 0;
    while at < size {
        let count = (size - at).min(BUFFER_BYTES as u64) as usize;
        file.read_exact(&mut actual[..count])?;
        expected.render(at, &mut wanted[..count])?;
        if actual[..count] != wanted[..count] {
            return Err(format!(
                "exact recipe bytes mismatch at {} offset {at}",
                path.display()
            )
            .into());
        }
        at += count as u64;
    }
    check_stable(&file, path, &before)
}

pub fn verify_tree(
    root: &Path,
    expected: &BTreeMap<String, Expected>,
    ignore_link_mtime: bool,
) -> Result<Inventory> {
    let observed = enumerate(root)?;
    if observed.len() != expected.len() || observed.keys().ne(expected.keys()) {
        return Err(format!("exact namespace mismatch: {}", root.display()).into());
    }
    let mut totals = ObservedTotals::default();
    let mut regular_inodes = BTreeSet::new();
    for (path, value) in expected {
        let entry = &value.entry;
        let actual = &observed[path];
        let kind = match entry.entry {
            EntryKind::Directory => "directory",
            EntryKind::File { .. } => "file",
            EntryKind::Link { .. } => "link",
        };
        if actual.kind != kind
            || actual.mode != entry.mode
            || (!(ignore_link_mtime && kind == "link")
                && (actual.mtime_seconds != entry.mtime_seconds || actual.mtime_nanoseconds != 0))
        {
            return Err(format!("kind/mode/mtime mismatch: {}", root.join(path).display()).into());
        }
        totals.max_depth = totals.max_depth.max(crate::plan::depth(path));
        match &entry.entry {
            EntryKind::Directory => totals.directories += 1,
            EntryKind::Link { target } => {
                totals.links += 1;
                if fs::read_link(root.join(path))?.as_os_str() != std::ffi::OsStr::new(target) {
                    return Err("literal link mismatch".into());
                }
            }
            EntryKind::File { size, .. } => {
                if !regular_inodes.insert((actual.device, actual.inode)) {
                    return Err("unexpected within-tree hardlink alias".into());
                }
                exact_recipe(&root.join(path), value)?;
                totals.files += 1;
                totals.logical_bytes += size;
                // Physical st_blocks is environmental, not planned written-byte count.
                totals.allocated_bytes += actual.allocated_512_blocks * 512;
            }
        }
    }
    Ok(Inventory {
        totals,
        bindings: observed.into_values().collect(),
    })
}

pub fn exact_files(a: &Path, b: &Path) -> Result<bool> {
    let mut a_file = open_regular(a)?;
    let mut b_file = open_regular(b)?;
    let a_before = a_file.metadata()?;
    let b_before = b_file.metadata()?;
    let mut equal = a_before.len() == b_before.len();
    if equal {
        let mut a_buf = vec![0; BUFFER_BYTES];
        let mut b_buf = vec![0; BUFFER_BYTES];
        let mut remaining = a_before.len();
        while remaining > 0 {
            let count = remaining.min(BUFFER_BYTES as u64) as usize;
            a_file.read_exact(&mut a_buf[..count])?;
            b_file.read_exact(&mut b_buf[..count])?;
            if a_buf[..count] != b_buf[..count] {
                equal = false;
                break;
            }
            remaining -= count as u64;
        }
    }
    check_stable(&a_file, a, &a_before)?;
    check_stable(&b_file, b, &b_before)?;
    Ok(equal)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReferenceRow {
    pub destination: String,
    pub path: String,
    pub source_kind: Option<String>,
    pub target_kind: Option<String>,
    pub kind_equal: bool,
    pub size_equal: Option<bool>,
    pub mtime_equal: Option<bool>,
    pub mode_equal: Option<bool>,
    pub bytes_equal: Option<bool>,
    pub link_equal: Option<bool>,
    pub mutation_classes: Vec<MutationClass>,
}

/// Canonical union including added/removed/renamed coordinates. Full logical
/// comparisons are direct reads, not equality inferred from SHA-256 witnesses.
pub fn reference_rows(
    source: &Path,
    target: &Path,
    destination: &DestinationPlan,
) -> Result<Vec<ReferenceRow>> {
    let a = enumerate(source)?;
    let b = enumerate(target)?;
    let paths: BTreeSet<_> = a.keys().chain(b.keys()).collect();
    let mut rows = Vec::with_capacity(paths.len());
    let mut labels = BTreeMap::new();
    for m in &destination.mutations {
        labels.insert(m.path.as_str(), m.class);
        if let Operation::Rename { to } = &m.op {
            labels.insert(to.as_str(), m.class);
        }
    }
    for path in paths {
        let sa = a.get(path);
        let sb = b.get(path);
        let both = sa.zip(sb);
        let kind_equal = both.is_some_and(|(a, b)| a.kind == b.kind);
        let bytes_equal = if both.is_some_and(|(a, b)| a.kind == "file" && b.kind == "file") {
            Some(exact_files(&source.join(path), &target.join(path))?)
        } else {
            None
        };
        let link_equal = if both.is_some_and(|(a, b)| a.kind == "link" && b.kind == "link") {
            Some(fs::read_link(source.join(path))? == fs::read_link(target.join(path))?)
        } else {
            None
        };
        let mut mutation_classes = Vec::new();
        let mut at = path.as_str();
        loop {
            if let Some(class) = labels.get(at) {
                mutation_classes.push(*class);
            }
            if at.is_empty() {
                break;
            }
            at = crate::plan::parent(at);
        }
        rows.push(ReferenceRow {
            destination: destination.id.clone(),
            path: path.clone(),
            source_kind: sa.map(|s| s.kind.clone()),
            target_kind: sb.map(|s| s.kind.clone()),
            kind_equal,
            size_equal: both.map(|(a, b)| a.size == b.size),
            mtime_equal: both.map(|(a, b)| {
                (a.mtime_seconds, a.mtime_nanoseconds) == (b.mtime_seconds, b.mtime_nanoseconds)
            }),
            mode_equal: both.map(|(a, b)| a.mode == b.mode),
            bytes_equal,
            link_equal,
            mutation_classes,
        });
    }
    Ok(rows)
}
