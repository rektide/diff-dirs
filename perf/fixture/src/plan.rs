use crate::mutation::{DestinationPlan, plan_destination};
use crate::payload::{Payload, Range};
use crate::rng::{SplitMix64, WeightedPool, derive};
use crate::spec::{ContentKind, FixtureSpec, GENERATOR, PLAN_SCHEMA, apportion, valid_component};
use crate::{Result, canonical, sha256};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum EntryKind {
    Directory,
    File { size: u64, payload: Payload },
    Link { target: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub path: String,
    pub mode: u32,
    pub mtime_seconds: i64,
    pub entry: EntryKind,
}
impl Entry {
    pub fn size(&self) -> Option<u64> {
        if let EntryKind::File { size, .. } = self.entry {
            Some(size)
        } else {
            None
        }
    }
    pub fn payload(&self) -> Option<&Payload> {
        if let EntryKind::File { payload, .. } = &self.entry {
            Some(payload)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Totals {
    pub files: u64,
    pub directories: u64,
    pub links: u64,
    pub max_depth: u32,
    pub logical_bytes: u64,
    pub written_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub generator: String,
    pub spec: FixtureSpec,
    /// Includes the root at empty path; sorted by raw ASCII path.
    pub entries: Vec<Entry>,
    pub totals: Totals,
    pub destinations: Vec<DestinationPlan>,
    pub mutation_write_bytes: u64,
}

pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}
pub fn depth(path: &str) -> u32 {
    if path.is_empty() {
        0
    } else {
        path.bytes().filter(|b| *b == b'/').count() as u32 + 1
    }
}
pub fn beneath(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|suffix| suffix.starts_with('/'))
}
pub fn subtree_count(entries: &[Entry], root: &str) -> u64 {
    let prefix = format!("{root}/");
    let start = entries.partition_point(|e| e.path.as_str() < prefix.as_str());
    let count = entries[start..].partition_point(|e| e.path.starts_with(&prefix));
    1 + count as u64
}
pub fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.into()
    } else {
        format!("{parent}/{name}")
    }
}

fn name(prefix: char, index: u64, spec: &FixtureSpec) -> String {
    let id = format!("{prefix}{index:010}");
    let mut rng = SplitMix64(derive(spec.seed, &["shape", "name", &id]));
    let len = spec.shape.name_min
        + rng.below(u64::from(spec.shape.name_max - spec.shape.name_min + 1)) as u32;
    let mut out = id;
    while out.len() < len as usize {
        out.push((b'a' + rng.below(26) as u8) as char);
    }
    out
}

fn weight(path: &str, spec: &FixtureSpec) -> u64 {
    let base = spec.shape.depth_weights[depth(path) as usize];
    if path.starts_with("d0000000000") {
        base * u64::from(spec.shape.hot_subtree_multiplier)
    } else {
        base
    }
}

pub fn generate(mut spec: FixtureSpec) -> Result<Plan> {
    spec.validate()?;
    spec.destinations.sort_by(|a, b| a.id.cmp(&b.id));
    let shape = &spec.shape;
    let mut rng = SplitMix64(derive(spec.seed, &["shape"]));
    let mut directories = vec![String::new()];
    let mut children = vec![0u32; shape.directories as usize + 1];
    let mut pool = WeightedPool::new(children.len());
    if shape.depth > 1 {
        pool.set(0, weight("", &spec));
    }
    // Reserve a spine; final deepest regular file supplies the exact requested depth.
    for i in 0..shape.directories {
        let p = if i < u64::from(shape.depth - 1) {
            i as usize
        } else {
            pool.draw(&mut rng)
                .ok_or("impossible directory count/depth/fanout")?
        };
        let path = join(&directories[p], &name('d', i, &spec));
        children[p] += 1;
        if children[p] == shape.directory_fanout {
            pool.set(p, 0);
        }
        if depth(&path) < shape.depth - 1 {
            pool.set(directories.len(), weight(&path, &spec));
        }
        directories.push(path);
    }
    let mut entries: Vec<_> = directories
        .iter()
        .enumerate()
        .map(|(i, path)| Entry {
            id: if i == 0 {
                "root".into()
            } else {
                format!("d{:010}", i - 1)
            },
            path: path.clone(),
            mode: spec.metadata.directory_mode,
            mtime_seconds: spec.metadata.epoch_seconds,
            entry: EntryKind::Directory,
        })
        .collect();
    let mut leaf_pool = WeightedPool::new(directories.len());
    for (i, path) in directories.iter().enumerate() {
        leaf_pool.set(i, weight(path, &spec));
    }
    let mut leaves = vec![0u32; directories.len()];
    // Threshold reservations precede apportionment of the remaining file-count quotas.
    let reserved: Vec<u64> = [
        0, 16383, 16384, 16385, 32767, 32768, 32769, 98317, 131072, 65536, 65536, 65536,
    ]
    .into_iter()
    .take(shape.files as usize)
    .collect();
    if reserved
        .iter()
        .any(|size| *size > spec.budgets.max_file_bytes)
    {
        return Err("max file size excludes reserved threshold cases".into());
    }
    let remaining = shape.files - reserved.len() as u64;
    let quotas = apportion(
        remaining,
        &spec.sizes.iter().map(|b| b.weight).collect::<Vec<_>>(),
    )?;
    let mut sizes = Vec::with_capacity(shape.files as usize);
    let mut sizes_rng = SplitMix64(derive(spec.seed, &["sizes"]));
    for (bucket, count) in spec.sizes.iter().zip(quotas) {
        for _ in 0..count {
            sizes.push(bucket.min + sizes_rng.below(bucket.max - bucket.min + 1));
        }
    }
    sizes_rng.shuffle(&mut sizes);
    let sizes: Vec<_> = reserved.into_iter().chain(sizes).collect();
    let kinds: Vec<_> = spec.content_weights.keys().copied().collect();
    let quotas = apportion(
        remaining,
        &kinds
            .iter()
            .map(|k| spec.content_weights[k])
            .collect::<Vec<_>>(),
    )?;
    let mut contents = Vec::new();
    for (kind, count) in kinds.into_iter().zip(quotas) {
        contents.extend(std::iter::repeat_n(kind, count as usize));
    }
    SplitMix64(derive(spec.seed, &["payload", "classes"])).shuffle(&mut contents);
    let reserved_kinds = [
        ContentKind::Random,
        ContentKind::Random,
        ContentKind::Repeated,
        ContentKind::CommonHeader,
        ContentKind::Random,
        ContentKind::CommonHeader,
        ContentKind::Random,
        ContentKind::CommonHeader,
        ContentKind::Repeated,
        ContentKind::ZeroAllocated,
        ContentKind::Sparse,
        ContentKind::AllHole,
    ];
    let kinds: Vec<_> = reserved_kinds
        .into_iter()
        .take(shape.files as usize)
        .chain(contents)
        .collect();
    for (i, (size, kind)) in sizes.into_iter().zip(kinds).enumerate() {
        let p = if i == 0 {
            (shape.depth - 1) as usize
        } else {
            leaf_pool.draw(&mut rng).ok_or("leaf fanout exhausted")?
        };
        leaves[p] += 1;
        if leaves[p] == shape.leaf_fanout {
            leaf_pool.set(p, 0);
        }
        let id = format!("f{i:010}");
        entries.push(Entry {
            path: join(&directories[p], &name('f', i as u64, &spec)),
            mode: spec.metadata.file_mode,
            mtime_seconds: spec.metadata.epoch_seconds,
            entry: EntryKind::File {
                size,
                payload: Payload::new(
                    kind,
                    derive(spec.seed, &["payload", &id]),
                    size,
                    spec.common_header_bytes,
                ),
            },
            id,
        });
    }
    for i in 0..shape.links {
        let p = leaf_pool
            .draw(&mut rng)
            .ok_or("link leaf fanout exhausted")?;
        leaves[p] += 1;
        if leaves[p] == shape.leaf_fanout {
            leaf_pool.set(p, 0);
        }
        entries.push(Entry {
            id: format!("l{i:010}"),
            path: join(&directories[p], &name('l', i, &spec)),
            mode: 0o777,
            mtime_seconds: spec.metadata.epoch_seconds,
            entry: EntryKind::Link {
                target: match i % 3 {
                    0 => "../relative-target",
                    1 => "dangling-target-a",
                    _ => "./literal-target",
                }
                .into(),
            },
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let totals = totals(&entries)?;
    if totals.logical_bytes > spec.budgets.source_logical_bytes
        || totals.written_bytes > spec.budgets.source_written_bytes
    {
        return Err(format!(
            "source budget exceeded: planned {} logical / {} written bytes",
            totals.logical_bytes, totals.written_bytes
        )
        .into());
    }
    let mut destinations = Vec::new();
    let mut mutation_write_bytes = 0u64;
    for destination in &spec.destinations {
        let plan = plan_destination(&spec, &entries, destination)?;
        mutation_write_bytes = mutation_write_bytes
            .checked_add(plan.write_bytes)
            .ok_or("mutation byte overflow")?;
        destinations.push(plan);
    }
    let plan = Plan {
        schema: PLAN_SCHEMA.into(),
        generator: GENERATOR.into(),
        spec,
        entries,
        totals,
        destinations,
        mutation_write_bytes,
    };
    plan.validate()?;
    Ok(plan)
}

pub fn totals(entries: &[Entry]) -> Result<Totals> {
    let mut out = Totals::default();
    for entry in entries {
        out.max_depth = out.max_depth.max(depth(&entry.path));
        match &entry.entry {
            EntryKind::Directory => out.directories += 1,
            EntryKind::Link { .. } => out.links += 1,
            EntryKind::File { size, payload } => {
                out.files += 1;
                out.logical_bytes = out
                    .logical_bytes
                    .checked_add(*size)
                    .ok_or("logical byte overflow")?;
                for range in &payload.written {
                    out.written_bytes = out
                        .written_bytes
                        .checked_add(range.length)
                        .ok_or("written byte overflow")?;
                }
            }
        }
    }
    Ok(out)
}

pub fn validate_entries(entries: &[Entry], spec: &FixtureSpec) -> Result<()> {
    let mut seen = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut dir_children: BTreeMap<&str, u32> = BTreeMap::new();
    let mut leaf_children: BTreeMap<&str, u32> = BTreeMap::new();
    let mut previous: Option<&str> = None;
    for entry in entries {
        let path = entry.path.as_str();
        if previous.is_some_and(|p| p >= path)
            || !ids.insert(&entry.id)
            || !valid_component(&entry.id)
            || path.len() > spec.budgets.max_path_bytes as usize
            || depth(path) > spec.shape.depth
            || entry.mode & !0o777 != 0
            || entry.mtime_seconds < 0
        {
            return Err(format!("invalid/unsorted/duplicate entry {}", entry.path).into());
        }
        previous = Some(path);
        if path.is_empty() {
            if !matches!(entry.entry, EntryKind::Directory) {
                return Err("root must be directory".into());
            }
        } else {
            if path.split('/').any(|n| {
                !valid_component(n)
                    || n.len() < spec.shape.name_min as usize
                    || n.len() > spec.shape.name_max as usize
            }) || !seen
                .get(parent(path))
                .is_some_and(|e: &&Entry| matches!(e.entry, EntryKind::Directory))
            {
                return Err(format!("unsafe path or non-directory parent: {path}").into());
            }
            let counts = if matches!(entry.entry, EntryKind::Directory) {
                &mut dir_children
            } else {
                &mut leaf_children
            };
            *counts.entry(parent(path)).or_default() += 1;
        }
        match &entry.entry {
            EntryKind::File { size, payload } => {
                if *size > spec.budgets.max_file_bytes
                    || payload.common_header_bytes > *size
                    || entry.mode & 0o600 != 0o600
                {
                    return Err("invalid file size/mode/payload".into());
                }
                let mut end = 0;
                for Range { offset, length } in &payload.written {
                    let next = offset
                        .checked_add(*length)
                        .ok_or("payload range overflow")?;
                    if *length == 0 || *offset < end || next > *size {
                        return Err("invalid payload range".into());
                    }
                    end = next;
                }
                if matches!(payload.kind, ContentKind::AllHole) && !payload.written.is_empty() {
                    return Err("all-hole recipe writes bytes".into());
                }
            }
            EntryKind::Link { target } => {
                if target.is_empty()
                    || target.len() > 4095
                    || target.contains('\0')
                    || entry.mode != 0o777
                {
                    return Err("invalid literal link".into());
                }
            }
            EntryKind::Directory => {
                if entry.mode & 0o700 != 0o700 {
                    return Err("directory must be owner traversable".into());
                }
            }
        }
        seen.insert(path, entry);
    }
    if entries.first().is_none_or(|e| !e.path.is_empty())
        || entries.len() as u64 > spec.budgets.max_entries
        || dir_children
            .values()
            .any(|n| *n > spec.shape.directory_fanout)
        || leaf_children.values().any(|n| *n > spec.shape.leaf_fanout)
    {
        return Err("entry/fanout limit exceeded".into());
    }
    Ok(())
}

impl Plan {
    pub fn bytes(&self) -> Result<Vec<u8>> {
        canonical(self)
    }
    pub fn identity(&self) -> Result<String> {
        Ok(sha256(&self.bytes()?))
    }
    pub fn read(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)?;
        let plan: Self = serde_json::from_slice(&bytes)?;
        if plan.bytes()? != bytes {
            return Err("plan must use canonical compact JSON and one trailing newline".into());
        }
        plan.validate()?;
        Ok(plan)
    }
    pub fn validate(&self) -> Result<()> {
        self.spec.validate()?;
        if self.schema != PLAN_SCHEMA || self.generator != GENERATOR {
            return Err("unknown plan/generator version".into());
        }
        validate_entries(&self.entries, &self.spec)?;
        let actual = totals(&self.entries)?;
        if actual != self.totals
            || actual.files != self.spec.shape.files
            || actual.directories != self.spec.shape.directories + 1
            || actual.links != self.spec.shape.links
            || actual.max_depth != self.spec.shape.depth
            || actual.logical_bytes > self.spec.budgets.source_logical_bytes
            || actual.written_bytes > self.spec.budgets.source_written_bytes
        {
            return Err("source count/depth/byte total mismatch".into());
        }
        if self.destinations.len() != self.spec.destinations.len() {
            return Err("destination count mismatch".into());
        }
        let mut writes = 0u64;
        let mut previous: Option<&str> = None;
        for (d, spec) in self.destinations.iter().zip(&self.spec.destinations) {
            if d.id != spec.id || previous.is_some_and(|id| id >= d.id.as_str()) {
                return Err("destination ID/order mismatch".into());
            }
            previous = Some(&d.id);
            d.validate(&self.spec, &self.entries, spec)?;
            writes = writes
                .checked_add(d.write_bytes)
                .ok_or("mutation byte overflow")?;
        }
        if writes != self.mutation_write_bytes || writes > self.spec.budgets.mutation_write_bytes {
            return Err(format!("mutation budget mismatch/exceeded: {writes}").into());
        }
        Ok(())
    }
}
