use crate::Result;
use crate::payload::{Payload, Range};
use crate::plan::{Entry, EntryKind, beneath, join, parent, subtree_count};
use crate::rng::{SplitMix64, derive};
use crate::spec::{ContentKind, DestinationSpec, FixtureSpec, MutationClass, Quotas, apportion};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Operation {
    Xor {
        offset: u64,
        mask: u8,
    },
    Resize {
        new_size: u64,
        append_byte: u8,
    },
    Mtime {
        seconds: i64,
    },
    Mode {
        mode: u32,
    },
    Add {
        entry: Entry,
    },
    Remove,
    Rename {
        to: String,
    },
    TypeToLink {
        target: String,
    },
    EqualIndependent,
    Cow {
        range: Range,
        xor: Option<(u64, u8)>,
    },
    HolePunch {
        range: Range,
    },
    HoleFill {
        range: Range,
    },
    LinkTarget {
        target: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Mutation {
    pub id: String,
    pub class: MutationClass,
    pub path: String,
    pub affected_entries: u64,
    pub write_bytes: u64,
    pub op: Operation,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResolvedQuotas {
    pub basis_points: Option<u32>,
    pub numerator: u64,
    pub denominator: u64,
    pub eligible_population: String,
    pub requested: u64,
    pub counts: BTreeMap<MutationClass, u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DestinationPlan {
    pub id: String,
    pub profile: String,
    pub seed: u64,
    pub quotas: ResolvedQuotas,
    pub mutations: Vec<Mutation>,
    pub write_bytes: u64,
}

pub fn resolve(spec: &FixtureSpec, d: &DestinationSpec) -> Result<ResolvedQuotas> {
    let (basis_points, numerator, denominator, counts) = match &d.quotas {
        Quotas::Exact { counts } => {
            let total = counts
                .values()
                .try_fold(0u64, |n, c| n.checked_add(*c).ok_or("quota overflow"))?;
            (None, total, 1, counts.clone())
        }
        Quotas::Rate {
            basis_points,
            weights,
        } => {
            let numerator = spec.shape.files * u64::from(*basis_points);
            let count = numerator / 10000;
            let shares = apportion(
                count,
                &MutationClass::ALL
                    .iter()
                    .map(|c| *weights.get(c).unwrap_or(&0))
                    .collect::<Vec<_>>(),
            )?;
            (
                Some(*basis_points),
                numerator,
                10000,
                MutationClass::ALL.into_iter().zip(shares).collect(),
            )
        }
    };
    let counts: BTreeMap<_, _> = MutationClass::ALL
        .into_iter()
        .map(|c| (c, *counts.get(&c).unwrap_or(&0)))
        .collect();
    let requested = counts
        .values()
        .try_fold(0u64, |n, c| n.checked_add(*c).ok_or("quota overflow"))?;
    if requested > spec.budgets.max_entries {
        return Err("mutation root quota exceeds entry budget".into());
    }
    Ok(ResolvedQuotas {
        basis_points,
        numerator,
        denominator,
        eligible_population: "source-regular-files".into(),
        requested,
        counts,
    })
}

fn overlaps(reserved: &BTreeSet<String>, path: &str) -> bool {
    let mut at = path;
    loop {
        if reserved.contains(at) {
            return true;
        }
        if at.is_empty() {
            break;
        }
        at = parent(at);
    }
    let prefix = format!("{path}/");
    reserved
        .range(prefix.clone()..)
        .next()
        .is_some_and(|s| s.starts_with(&prefix))
}

fn eligible(entry: &Entry, class: MutationClass, subtree: bool) -> bool {
    let size = entry.size();
    match class {
        MutationClass::BytesEarly => size.is_some_and(|n| n > 0),
        MutationClass::BytesBetweenPrefixes => size.is_some_and(|n| n > 16384),
        MutationClass::BytesLate => size.is_some_and(|n| {
            n > 32769
                && entry.payload().is_some_and(|p| {
                    p.kind != ContentKind::CommonHeader || n > p.common_header_bytes
                })
        }),
        MutationClass::CowEqual | MutationClass::CowChanged => size.is_some_and(|n| n >= 12288),
        MutationClass::HolePunch => {
            size.is_some_and(|n| n >= 12288)
                && entry
                    .payload()
                    .is_some_and(|p| p.kind == ContentKind::ZeroAllocated)
        }
        MutationClass::HoleFill => {
            size.is_some_and(|n| n >= 12288)
                && entry.payload().is_some_and(|p| {
                    p.kind == ContentKind::Sparse
                        && !p
                            .written
                            .iter()
                            .any(|r| r.offset < 8192 && r.offset + r.length > 4096)
                })
        }
        MutationClass::LinkTarget => matches!(entry.entry, EntryKind::Link { .. }),
        MutationClass::Remove | MutationClass::Rename if subtree => {
            !entry.path.is_empty() && matches!(entry.entry, EntryKind::Directory)
        }
        MutationClass::Add => matches!(entry.entry, EntryKind::Directory),
        _ => size.is_some(),
    }
}

fn fresh_name(index: u64, spec: &FixtureSpec) -> String {
    let mut name = format!("x{index:010}a");
    while name.len() < spec.shape.name_min as usize {
        name.push('a');
    }
    name
}

fn mutation_mtime(entry: &Entry, spec: &FixtureSpec) -> Result<i64> {
    entry
        .mtime_seconds
        .checked_add(spec.metadata.mtime_delta_seconds)
        .ok_or_else(|| {
            format!(
                "invalid mtime-only timestamp at {}: source mtime plus delta overflows i64",
                entry.path
            )
            .into()
        })
}

pub fn plan_destination(
    spec: &FixtureSpec,
    entries: &[Entry],
    d: &DestinationSpec,
) -> Result<DestinationPlan> {
    let seed = d
        .seed
        .unwrap_or_else(|| derive(spec.seed, &["destination", &d.id]));
    let quotas = resolve(spec, d)?;
    let mut reserved = BTreeSet::new();
    let mut mutations = Vec::new();
    let mut fresh = 0;
    let mut leaf_counts = BTreeMap::<String, u32>::new();
    for e in entries
        .iter()
        .filter(|e| !matches!(e.entry, EntryKind::Directory))
    {
        *leaf_counts.entry(parent(&e.path).into()).or_default() += 1;
    }
    // Structural roots first, scarce representation classes next, then long-file
    // classes. The journal retains this explicit order; no hidden compound edits.
    let order = [
        MutationClass::Remove,
        MutationClass::Rename,
        MutationClass::TypeChange,
        MutationClass::HolePunch,
        MutationClass::HoleFill,
        MutationClass::BytesLate,
        MutationClass::BytesBetweenPrefixes,
        MutationClass::CowEqual,
        MutationClass::CowChanged,
        MutationClass::BytesEarly,
        MutationClass::BytesResize,
        MutationClass::MtimeOnly,
        MutationClass::ModeOnly,
        MutationClass::EqualIndependent,
        MutationClass::LinkTarget,
        MutationClass::Add,
    ];
    for class in order {
        let count = quotas.counts[&class];
        let mut rng = SplitMix64(derive(seed, &["mutation", class.name()]));
        let mut candidates: Vec<_> = entries
            .iter()
            .filter(|e| eligible(e, class, d.structural_subtrees))
            .collect();
        rng.shuffle(&mut candidates);
        let mut selected = 0;
        let mut candidate_index = 0;
        let mut prior_round = 0;
        loop {
            if selected == count || candidates.is_empty() {
                break;
            }
            if candidate_index == candidates.len() {
                if class != MutationClass::Add || selected == prior_round {
                    break;
                }
                candidate_index = 0;
                prior_round = selected;
            }
            let entry = candidates[candidate_index];
            candidate_index += 1;
            if class != MutationClass::Add && overlaps(&reserved, &entry.path) {
                continue;
            }
            if class == MutationClass::Add {
                if leaf_counts.get(&entry.path).copied().unwrap_or(0) >= spec.shape.leaf_fanout {
                    continue;
                }
                // An add may share a parent, never a reserved structural root.
                let mut at = entry.path.as_str();
                let mut blocked = reserved.contains(at);
                while !at.is_empty() {
                    at = parent(at);
                    blocked |= reserved.contains(at);
                }
                if blocked {
                    continue;
                }
            }
            let path = if class == MutationClass::Add {
                join(&entry.path, &fresh_name(fresh, spec))
            } else {
                entry.path.clone()
            };
            if class == MutationClass::Add {
                *leaf_counts.entry(entry.path.clone()).or_default() += 1;
            }
            let size = entry.size().unwrap_or(0);
            let op = match class {
                MutationClass::BytesEarly => Operation::Xor {
                    offset: rng.below(size.min(16384)),
                    mask: 1 + rng.below(255) as u8,
                },
                MutationClass::BytesBetweenPrefixes => Operation::Xor {
                    offset: 16384 + rng.below(size.min(32768) - 16384),
                    mask: 1 + rng.below(255) as u8,
                },
                MutationClass::BytesLate => {
                    let start = if entry.payload().unwrap().kind == ContentKind::CommonHeader {
                        32769.max(entry.payload().unwrap().common_header_bytes)
                    } else {
                        32769
                    };
                    Operation::Xor {
                        offset: start + rng.below(size - start),
                        mask: 1 + rng.below(255) as u8,
                    }
                }
                MutationClass::BytesResize => Operation::Resize {
                    new_size: if size > 0
                        && (rng.below(2) == 0 || size + 17 > spec.budgets.max_file_bytes)
                    {
                        size - 1
                    } else {
                        size + 17
                    },
                    append_byte: 0x5a,
                },
                MutationClass::MtimeOnly => Operation::Mtime {
                    seconds: mutation_mtime(entry, spec)?,
                },
                MutationClass::ModeOnly => Operation::Mode {
                    mode: entry.mode ^ 0o100,
                },
                MutationClass::Remove => Operation::Remove,
                MutationClass::Rename => Operation::Rename {
                    to: join(parent(&entry.path), &fresh_name(fresh, spec)),
                },
                MutationClass::TypeChange => Operation::TypeToLink {
                    target: "changed-type-target".into(),
                },
                MutationClass::EqualIndependent => Operation::EqualIndependent,
                MutationClass::CowEqual | MutationClass::CowChanged => {
                    let offset = ((size - 4097) / 4096) * 4096;
                    Operation::Cow {
                        range: Range {
                            offset,
                            length: 4096,
                        },
                        xor: if class == MutationClass::CowChanged {
                            Some((offset + 71, 0xa5))
                        } else {
                            None
                        },
                    }
                }
                MutationClass::HolePunch => Operation::HolePunch {
                    range: Range {
                        offset: 4096,
                        length: 4096,
                    },
                },
                MutationClass::HoleFill => Operation::HoleFill {
                    range: Range {
                        offset: 4096,
                        length: 4096,
                    },
                },
                MutationClass::LinkTarget => {
                    let EntryKind::Link { target } = &entry.entry else {
                        unreachable!()
                    };
                    let mut bytes = target.as_bytes().to_vec();
                    let last = bytes.last_mut().unwrap();
                    *last = if *last == b'a' { b'b' } else { b'a' };
                    Operation::LinkTarget {
                        target: String::from_utf8(bytes)?,
                    }
                }
                MutationClass::Add => Operation::Add {
                    entry: Entry {
                        id: format!("a{fresh:010}"),
                        path: path.clone(),
                        mode: spec.metadata.file_mode,
                        mtime_seconds: spec.metadata.epoch_seconds,
                        entry: EntryKind::File {
                            size: 4096,
                            payload: Payload::new(
                                ContentKind::Random,
                                derive(seed, &["mutation", "add", &fresh.to_string()]),
                                4096,
                                4096,
                            ),
                        },
                    },
                },
            };
            let affected_entries = if matches!(op, Operation::Remove | Operation::Rename { .. }) {
                subtree_count(entries, &entry.path)
            } else {
                1
            };
            let write_bytes = writes(&op, size)?;
            if matches!(op, Operation::Remove) && entry.size().is_some() {
                *leaf_counts.get_mut(parent(&entry.path)).unwrap() -= 1;
            }
            if let Operation::Rename { to } = &op {
                reserved.insert(to.clone());
            }
            reserved.insert(path.clone());
            mutations.push(Mutation {
                id: format!("{}-m{:010}", d.id, mutations.len()),
                class,
                path,
                affected_entries,
                write_bytes,
                op,
            });
            fresh += 1;
            selected += 1;
        }
        if selected != count {
            return Err(format!(
                "destination {} class {} quota shortage: requested {count}, eligible disjoint roots {selected}",
                d.id,
                class.name()
            )
            .into());
        }
    }
    let write_bytes = mutations.iter().try_fold(0u64, |n, m| {
        n.checked_add(m.write_bytes).ok_or("mutation byte overflow")
    })?;
    let out = DestinationPlan {
        id: d.id.clone(),
        profile: d.profile.clone(),
        seed,
        quotas,
        mutations,
        write_bytes,
    };
    out.validate(spec, entries, d)?;
    Ok(out)
}

pub fn writes(op: &Operation, size: u64) -> Result<u64> {
    Ok(match op {
        Operation::Xor { .. } => 1,
        Operation::Resize { new_size, .. } => new_size.saturating_sub(size),
        Operation::EqualIndependent => size,
        Operation::Cow { range, .. } | Operation::HoleFill { range } => range.length,
        Operation::Add { entry } => entry
            .payload()
            .ok_or("add must be a regular file")?
            .written
            .iter()
            .try_fold(0u64, |n, r| {
                n.checked_add(r.length).ok_or("add write overflow")
            })?,
        _ => 0,
    })
}

impl DestinationPlan {
    pub fn validate(
        &self,
        spec: &FixtureSpec,
        entries: &[Entry],
        d: &DestinationSpec,
    ) -> Result<()> {
        if self.profile != d.profile
            || self.quotas != resolve(spec, d)?
            || self.seed
                != d.seed
                    .unwrap_or_else(|| derive(spec.seed, &["destination", &d.id]))
        {
            return Err("destination descriptor mismatch".into());
        }
        let by_path: BTreeMap<_, _> = entries.iter().map(|e| (e.path.as_str(), e)).collect();
        let mut reserved = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut counts: BTreeMap<_, u64> = MutationClass::ALL.into_iter().map(|c| (c, 0)).collect();
        let mut total_writes = 0u64;
        for m in &self.mutations {
            if !ids.insert(&m.id)
                || !crate::spec::valid_component(&m.id)
                || m.id.len() > 128
                || overlaps(&reserved, &m.path)
            {
                return Err("mutation collision/duplicate/unsafe ID".into());
            }
            let entry = by_path.get(m.path.as_str()).copied();
            let size = entry.and_then(Entry::size).unwrap_or(0);
            if m.class != MutationClass::Add
                && entry.is_none_or(|e| !eligible(e, m.class, d.structural_subtrees))
            {
                return Err("ineligible mutation coordinate".into());
            }
            let valid = match (&m.class, &m.op) {
                (MutationClass::BytesEarly, Operation::Xor { offset, mask }) => {
                    *mask != 0 && *offset < size.min(16384)
                }
                (MutationClass::BytesBetweenPrefixes, Operation::Xor { offset, mask }) => {
                    *mask != 0 && *offset >= 16384 && *offset < size.min(32768)
                }
                (MutationClass::BytesLate, Operation::Xor { offset, mask }) => {
                    *mask != 0
                        && *offset > 32768
                        && *offset < size
                        && entry.unwrap().payload().is_some_and(|p| {
                            p.kind != ContentKind::CommonHeader || *offset >= p.common_header_bytes
                        })
                }
                (MutationClass::BytesResize, Operation::Resize { new_size, .. }) => {
                    *new_size != size && *new_size <= spec.budgets.max_file_bytes
                }
                (MutationClass::MtimeOnly, Operation::Mtime { seconds }) => {
                    *seconds == mutation_mtime(entry.unwrap(), spec)?
                }
                (MutationClass::ModeOnly, Operation::Mode { mode }) => {
                    *mode == entry.unwrap().mode ^ 0o100
                }
                (MutationClass::Remove, Operation::Remove) => true,
                (MutationClass::Rename, Operation::Rename { to }) => {
                    if by_path.contains_key(to.as_str())
                        || overlaps(&reserved, to)
                        || beneath(to, &m.path)
                        || parent(to) != parent(&m.path)
                    {
                        return Err("rename destination collision".into());
                    }
                    reserved.insert(to.clone());
                    true
                }
                (MutationClass::TypeChange, Operation::TypeToLink { target }) => {
                    !target.is_empty() && !target.contains('\0')
                }
                (MutationClass::EqualIndependent, Operation::EqualIndependent) => true,
                (MutationClass::CowEqual, Operation::Cow { range, xor: None }) => {
                    valid_range(*range, size)
                }
                (
                    MutationClass::CowChanged,
                    Operation::Cow {
                        range,
                        xor: Some((offset, mask)),
                    },
                ) => {
                    valid_range(*range, size)
                        && *mask != 0
                        && *offset >= range.offset
                        && *offset < range.offset + range.length
                }
                (MutationClass::HolePunch, Operation::HolePunch { range })
                | (MutationClass::HoleFill, Operation::HoleFill { range }) => {
                    *range
                        == Range {
                            offset: 4096,
                            length: 4096,
                        }
                }
                (MutationClass::LinkTarget, Operation::LinkTarget { target }) => !target.is_empty()
                    && !target.contains('\0')
                    && entry.is_some_and(
                        |e| matches!(&e.entry, EntryKind::Link { target: old } if old != target),
                    ),
                (MutationClass::Add, Operation::Add { entry: new }) => {
                    new.path == m.path
                        && !by_path.contains_key(m.path.as_str())
                        && matches!(new.entry, EntryKind::File { .. })
                        && by_path
                            .get(parent(&m.path))
                            .is_some_and(|e| matches!(e.entry, EntryKind::Directory))
                }
                _ => false,
            };
            let affected = if matches!(m.op, Operation::Remove | Operation::Rename { .. }) {
                subtree_count(entries, &m.path)
            } else {
                1
            };
            if !valid || affected != m.affected_entries || writes(&m.op, size)? != m.write_bytes {
                return Err("invalid mutation operation/totals".into());
            }
            *counts.get_mut(&m.class).unwrap() += 1;
            reserved.insert(m.path.clone());
            total_writes = total_writes
                .checked_add(m.write_bytes)
                .ok_or("mutation byte overflow")?;
        }
        if total_writes != self.write_bytes || counts != self.quotas.counts {
            return Err("mutation count/write mismatch".into());
        }
        // Validate final shape/path safety without touching the filesystem.
        let expected = crate::oracle::expected_entries(entries, self, &BTreeSet::new())?;
        crate::plan::validate_entries(
            &expected
                .values()
                .map(|e| e.entry.clone())
                .collect::<Vec<_>>(),
            spec,
        )?;
        Ok(())
    }
}

fn valid_range(range: Range, size: u64) -> bool {
    range.length > 0
        && range.offset.is_multiple_of(4096)
        && range.length.is_multiple_of(4096)
        && range.offset > 0
        && range.end().is_some_and(|end| end < size)
}
