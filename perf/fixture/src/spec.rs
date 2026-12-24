use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SPEC_SCHEMA: &str = "diff-dirs.fixture-spec/v1";
pub const PLAN_SCHEMA: &str = "diff-dirs.fixture-plan/v1";
pub const GENERATOR: &str = "splitmix64-v1";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    Tiny,
    Mixed,
    DeepWide,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum ContentKind {
    Random,
    Repeated,
    CommonHeader,
    Sparse,
    AllHole,
    ZeroAllocated,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum MutationClass {
    BytesEarly,
    BytesBetweenPrefixes,
    BytesLate,
    BytesResize,
    MtimeOnly,
    ModeOnly,
    Add,
    Remove,
    Rename,
    TypeChange,
    EqualIndependent,
    CowEqual,
    CowChanged,
    HolePunch,
    HoleFill,
    LinkTarget,
}

impl MutationClass {
    /// Schema-defined quota/tie-break order (not map/string collation).
    pub const ALL: [Self; 16] = [
        Self::BytesEarly,
        Self::BytesBetweenPrefixes,
        Self::BytesLate,
        Self::BytesResize,
        Self::MtimeOnly,
        Self::ModeOnly,
        Self::Add,
        Self::Remove,
        Self::Rename,
        Self::TypeChange,
        Self::EqualIndependent,
        Self::CowEqual,
        Self::CowChanged,
        Self::HolePunch,
        Self::HoleFill,
        Self::LinkTarget,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::BytesEarly => "bytes-early",
            Self::BytesBetweenPrefixes => "bytes-between-prefixes",
            Self::BytesLate => "bytes-late",
            Self::BytesResize => "bytes-resize",
            Self::MtimeOnly => "mtime-only",
            Self::ModeOnly => "mode-only",
            Self::Add => "add",
            Self::Remove => "remove",
            Self::Rename => "rename",
            Self::TypeChange => "type-change",
            Self::EqualIndependent => "equal-independent",
            Self::CowEqual => "cow-equal",
            Self::CowChanged => "cow-changed",
            Self::HolePunch => "hole-punch",
            Self::HoleFill => "hole-fill",
            Self::LinkTarget => "link-target",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SizeBucket {
    pub min: u64,
    pub max: u64,
    pub weight: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// Directories excludes the root. Depth counts path components for all entries.
    pub files: u64,
    pub directories: u64,
    pub links: u64,
    pub depth: u32,
    pub directory_fanout: u32,
    pub leaf_fanout: u32,
    /// Parent weights for directory depths 0..depth, including the root.
    pub depth_weights: Vec<u64>,
    pub hot_subtree_multiplier: u32,
    pub name_min: u32,
    pub name_max: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Budgets {
    pub max_entries: u64,
    pub max_path_bytes: u32,
    pub max_depth: u32,
    pub max_file_bytes: u64,
    pub source_logical_bytes: u64,
    pub source_written_bytes: u64,
    pub mutation_write_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub epoch_seconds: i64,
    pub resolution_ns: u32,
    pub mtime_delta_seconds: i64,
    pub file_mode: u32,
    pub directory_mode: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum OptionalPolicy {
    Strict,
    AllowUnsupported,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Quotas {
    Exact {
        counts: BTreeMap<MutationClass, u64>,
    },
    /// floor(files * basis_points / 10000), apportioned across named classes.
    Rate {
        basis_points: u32,
        weights: BTreeMap<MutationClass, u64>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DestinationSpec {
    pub id: String,
    pub profile: String,
    pub seed: Option<u64>,
    pub quotas: Quotas,
    /// Remove/rename select disjoint nonempty subtrees instead of regular leaves.
    pub structural_subtrees: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FixtureSpec {
    pub schema: String,
    pub seed: u64,
    pub shape: Shape,
    pub sizes: Vec<SizeBucket>,
    pub content_weights: BTreeMap<ContentKind, u64>,
    pub common_header_bytes: u64,
    pub budgets: Budgets,
    pub metadata: Metadata,
    pub optional_policy: OptionalPolicy,
    pub destinations: Vec<DestinationSpec>,
}

/// Largest remainder; schema order of `weights` breaks ties, zero weights stay zero.
pub fn apportion(total: u64, weights: &[u64]) -> Result<Vec<u64>> {
    let sum: u128 = weights.iter().map(|x| u128::from(*x)).sum();
    if sum == 0 {
        return Err("positive weight required".into());
    }
    let mut result = Vec::with_capacity(weights.len());
    let mut remainders = Vec::with_capacity(weights.len());
    for (i, weight) in weights.iter().enumerate() {
        let product = u128::from(total) * u128::from(*weight);
        result.push((product / sum) as u64);
        remainders.push((i, product % sum));
    }
    remainders.sort_by_key(|(i, r)| (std::cmp::Reverse(*r), *i));
    let remaining = total - result.iter().sum::<u64>();
    for (i, _) in remainders.into_iter().take(remaining as usize) {
        result[i] += 1;
    }
    Ok(result)
}

impl FixtureSpec {
    pub fn preset(preset: Preset, seed: u64, destinations: usize) -> Self {
        let (files, directories, links, depth, df, lf, logical, written) = match preset {
            Preset::Tiny => (96, 24, 4, 6, 8, 32, 16 << 20, 16 << 20),
            Preset::Mixed => (20_000, 2_000, 200, 12, 32, 512, 4 << 30, 2 << 30),
            Preset::DeepWide => (100_000, 8_000, 1_000, 32, 128, 4096, 8 << 30, 4 << 30),
        };
        let mut spec = Self {
            schema: SPEC_SCHEMA.into(),
            seed,
            shape: Shape {
                files,
                directories,
                links,
                depth,
                directory_fanout: df,
                leaf_fanout: lf,
                depth_weights: (0..depth).map(|d| u64::from(depth - d)).collect(),
                hot_subtree_multiplier: 16,
                name_min: 12,
                name_max: 28,
            },
            sizes: vec![
                SizeBucket {
                    min: 0,
                    max: 0,
                    weight: 5,
                },
                SizeBucket {
                    min: 1,
                    max: 4096,
                    weight: 55,
                },
                SizeBucket {
                    min: 4097,
                    max: 65536,
                    weight: 30,
                },
                SizeBucket {
                    min: 65537,
                    max: 1 << 20,
                    weight: 9,
                },
                SizeBucket {
                    min: (1 << 20) + 1,
                    max: 8 << 20,
                    weight: 1,
                },
            ],
            content_weights: [
                (ContentKind::Random, 30),
                (ContentKind::Repeated, 20),
                (ContentKind::CommonHeader, 20),
                (ContentKind::Sparse, 15),
                (ContentKind::AllHole, 5),
                (ContentKind::ZeroAllocated, 10),
            ]
            .into(),
            common_header_bytes: 32768,
            budgets: Budgets {
                max_entries: files + directories + links + 1 + files / 2,
                max_path_bytes: 4095,
                max_depth: depth,
                max_file_bytes: 8 << 20,
                source_logical_bytes: logical,
                source_written_bytes: written,
                mutation_write_bytes: 8 << 30,
            },
            metadata: Metadata {
                epoch_seconds: 1_700_000_000,
                resolution_ns: 1_000_000_000,
                mtime_delta_seconds: 2,
                file_mode: 0o644,
                directory_mode: 0o755,
            },
            optional_policy: OptionalPolicy::Strict,
            destinations: Vec::new(),
        };
        if preset == Preset::Tiny {
            spec.sizes = vec![SizeBucket {
                min: 32769,
                max: 131072,
                weight: 1,
            }];
        } else if preset == Preset::DeepWide {
            spec.sizes = vec![
                SizeBucket {
                    min: 0,
                    max: 0,
                    weight: 10,
                },
                SizeBucket {
                    min: 1,
                    max: 4096,
                    weight: 60,
                },
                SizeBucket {
                    min: 4097,
                    max: 32768,
                    weight: 25,
                },
                SizeBucket {
                    min: 32769,
                    max: 256 << 10,
                    weight: 4,
                },
                SizeBucket {
                    min: (256 << 10) + 1,
                    max: 2 << 20,
                    weight: 1,
                },
            ];
        }
        for i in 0..destinations {
            let (profile, bp) = [
                ("clean", 0),
                ("very-sparse", 10),
                ("moderate", 1000),
                ("dense", 4000),
            ][i % 4];
            let quotas = if preset == Preset::Tiny && bp != 0 {
                let n = match i % 4 {
                    1 => 1,
                    2 => 2,
                    _ => 3,
                };
                let counts = MutationClass::ALL
                    .into_iter()
                    .map(|class| {
                        (
                            class,
                            if class == MutationClass::LinkTarget {
                                1
                            } else {
                                n
                            },
                        )
                    })
                    .collect();
                Quotas::Exact { counts }
            } else {
                // Links and rare hole classes have intentionally small shares of large rates.
                let weights = MutationClass::ALL
                    .into_iter()
                    .map(|class| {
                        (
                            class,
                            match class {
                                MutationClass::LinkTarget
                                | MutationClass::HoleFill
                                | MutationClass::HolePunch => 1,
                                _ => 8,
                            },
                        )
                    })
                    .collect();
                Quotas::Rate {
                    basis_points: bp,
                    weights,
                }
            };
            spec.destinations.push(DestinationSpec {
                id: format!("d{i}"),
                profile: profile.into(),
                seed: None,
                quotas,
                structural_subtrees: false,
            });
        }
        spec
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema != SPEC_SCHEMA {
            return Err("unknown fixture spec schema".into());
        }
        let s = &self.shape;
        if s.depth == 0
            || s.depth > self.budgets.max_depth
            || s.depth > 128
            || s.files == 0
            || s.directories < u64::from(s.depth - 1)
            || s.directory_fanout == 0
            || s.leaf_fanout == 0
            || s.depth_weights.len() != s.depth as usize
            || s.depth_weights.contains(&0)
            || s.hot_subtree_multiplier == 0
            || s.name_min < 12
            || s.name_max < s.name_min
            || s.name_max > 128
        {
            return Err("invalid count/depth/fanout/weight/name combination".into());
        }
        let entries = s
            .files
            .checked_add(s.directories)
            .and_then(|n| n.checked_add(s.links))
            .and_then(|n| n.checked_add(1))
            .ok_or("entry count overflow")?;
        if entries > self.budgets.max_entries
            || entries > 2_000_000
            || (s.files + s.links) > (s.directories + 1) * u64::from(s.leaf_fanout)
            || s.depth_weights.iter().any(|w| *w > 1_000_000)
            || s.hot_subtree_multiplier > 1_000_000
        {
            return Err("entry/fanout/weight budget exceeded".into());
        }
        let mut capacity = 0u64;
        let mut level = 1u64;
        for _ in 1..s.depth {
            level = level
                .saturating_mul(u64::from(s.directory_fanout))
                .min(2_000_000);
            capacity = capacity.saturating_add(level).min(2_000_000);
        }
        if s.directories > capacity {
            return Err("impossible directory count at requested depth/fanout".into());
        }
        let m = &self.metadata;
        if m.resolution_ns == 0
            || !1_000_000_000u32.is_multiple_of(m.resolution_ns)
            || m.epoch_seconds < 0
            || m.epoch_seconds > 2_000_000_000
            || m.mtime_delta_seconds <= 0
            || m.mtime_delta_seconds > 86_400
            || m.file_mode & !0o777 != 0
            || m.file_mode & 0o600 != 0o600
            || m.directory_mode & !0o777 != 0
            || m.directory_mode & 0o700 != 0o700
        {
            return Err("invalid deterministic metadata policy".into());
        }
        if self.sizes.is_empty()
            || self.sizes.len() > 1024
            || self.budgets.max_file_bytes > i64::MAX as u64 - 17
            || self
                .sizes
                .iter()
                .any(|b| b.min > b.max || b.max > self.budgets.max_file_bytes || b.max == u64::MAX)
            || self.sizes.iter().all(|b| b.weight == 0)
            || self.content_weights.values().all(|w| *w == 0)
            || self.common_header_bytes < 32768
            || self.common_header_bytes > self.budgets.max_file_bytes
        {
            return Err("invalid size/content recipe".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        if self.destinations.is_empty() || self.destinations.len() > 1024 {
            return Err("need 1..1024 destinations".into());
        }
        for d in &self.destinations {
            if !valid_component(&d.id) || d.id.len() > 64 || !ids.insert(&d.id) {
                return Err("invalid/duplicate destination ID".into());
            }
            if let Quotas::Rate {
                basis_points,
                weights,
            } = &d.quotas
                && (*basis_points > 10000 || weights.values().all(|w| *w == 0))
            {
                return Err("invalid mutation rate/weights".into());
            }
        }
        Ok(())
    }
}

pub fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name != ".git"
        && name != ".jj"
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
