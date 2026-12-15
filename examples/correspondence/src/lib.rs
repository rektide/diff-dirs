//! Wave 2 correspondence specimens against `diff-dirs` `0.13.0` public crates:
//! - [`pick_two`]: multi-drive field survey with dense carrier, sparse base-retiring
//!   reader, post-unplug `seed_leaves` supplement construction, and decisive-unknown
//!   Round 2 `DeclaredExact` queries.
//! - [`linker`]: multi-layer peer directory linker using `TargetCensus`, shadow
//!   conflict detection, missing-member completeness semantics, and contested-only
//!   Round 2 `exact_bytes()` resolution.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use diff_dirs_tree_api::{DeclaredEntry, EntryView, GroupVisit, ObservationPolicy, ObservedLane};

pub mod linker;
pub mod pick_two;

/// One participating lane's demand-masked view of the current merged row name.
#[derive(Clone, Copy, Debug)]
pub struct RowMember<'a> {
    pub lane: usize,
    pub entry: EntryView<'a>,
}

/// User-space borrowed multi-lane row cursor over `0.13.0` [`ObservedLane`] views.
///
/// Merges lane-local entries in native byte order (`OsStr::as_encoded_bytes`) without
/// copying the directory or cloning any `OsString`/`PathBuf`. Callers reuse one
/// `Vec<RowMember<'a>>` across rows so row iteration performs zero per-row heap
/// allocations after warm-up.
pub struct RowCursor<'a, C> {
    lanes: Vec<ObservedLane<'a, C>>,
    heads: Vec<usize>,
    head_probes: usize,
    emitted_members: usize,
}

impl<'a, C> RowCursor<'a, C> {
    /// Borrow the requested participating lanes simultaneously from a live [`GroupVisit`].
    pub fn from_group<P, S, A>(group: &'a GroupVisit<'_, P, S, A>, lane_ids: &[usize]) -> Self
    where
        P: ObservationPolicy<Context = C>,
    {
        let mut lanes = Vec::with_capacity(lane_ids.len());
        for &lane_id in lane_ids {
            if let Some(obs) = group.lane(lane_id) {
                lanes.push(obs);
            }
        }
        let heads = vec![0; lanes.len()];
        Self {
            lanes,
            heads,
            head_probes: 0,
            emitted_members: 0,
        }
    }

    /// Borrow all currently participating lanes in binding order.
    pub fn all_participating<P, S, A>(group: &'a GroupVisit<'_, P, S, A>) -> Self
    where
        P: ObservationPolicy<Context = C>,
    {
        let ids = group.participating_lanes();
        Self::from_group(group, &ids)
    }

    /// Number of head comparisons/probes performed across all rows so far.
    pub fn head_probes(&self) -> usize {
        self.head_probes
    }

    /// Number of row members emitted across all rows so far.
    pub fn emitted_members(&self) -> usize {
        self.emitted_members
    }

    /// Advance to the next native-sorted basename present in at least one borrowed lane.
    ///
    /// Clears and fills `out_members` with all participating lanes exposing that name,
    /// in the cursor's binding order.
    pub fn next_row(&mut self, out_members: &mut Vec<RowMember<'a>>) -> Option<(&'a OsStr, &'a Path)> {
        out_members.clear();
        let mut min_name: Option<&'a OsStr> = None;

        for (pos, lane) in self.lanes.iter().enumerate() {
            let head = self.heads[pos];
            if head >= lane.len() {
                continue;
            }
            self.head_probes += 1;
            let name = lane.entry(head).name;
            match min_name {
                None => min_name = Some(name),
                Some(best) if name.as_encoded_bytes().cmp(best.as_encoded_bytes()) == Ordering::Less => {
                    min_name = Some(name);
                }
                _ => {}
            }
        }

        let target_name = min_name?;
        let mut rel: Option<&'a Path> = None;

        for (pos, lane) in self.lanes.iter().enumerate() {
            let head = self.heads[pos];
            if head >= lane.len() {
                continue;
            }
            let entry = lane.entry(head);
            if entry.name.as_encoded_bytes() == target_name.as_encoded_bytes() {
                if rel.is_none() {
                    rel = Some(entry.rel);
                }
                out_members.push(RowMember { lane: lane.lane(), entry });
                self.heads[pos] += 1;
                self.emitted_members += 1;
            }
        }

        Some((target_name, rel.expect("at least one member matched min_name")))
    }
}

/// Build a [`diff_dirs_tree_api::DirectoryInput::DeclaredExact`] directory map covering
/// every requested leaf path and all of its routing ancestor prefixes.
///
/// Every entry requests both source and target lookup (`source_requested: true`,
/// `target_requested: true`) and is deduplicated in native byte order per directory.
pub fn build_declared_exact_map(paths: impl IntoIterator<Item = PathBuf>) -> BTreeMap<PathBuf, Vec<DeclaredEntry>> {
    let mut per_dir: BTreeMap<PathBuf, BTreeSet<Vec<u8>>> = BTreeMap::new();
    let mut name_store: BTreeMap<(PathBuf, Vec<u8>), OsString> = BTreeMap::new();

    for path in paths {
        let mut cur = PathBuf::new();
        for comp in path.components() {
            let name = comp.as_os_str().to_os_string();
            let key = name.as_encoded_bytes().to_vec();
            per_dir.entry(cur.clone()).or_default().insert(key.clone());
            name_store.entry((cur.clone(), key)).or_insert_with(|| name.clone());
            cur.push(name);
        }
    }

    per_dir
        .into_iter()
        .map(|(dir, keys)| {
            let entries = keys
                .into_iter()
                .map(|key| {
                    let name = name_store.remove(&(dir.clone(), key)).expect("stored name");
                    DeclaredEntry {
                        name,
                        source_requested: true,
                        target_requested: true,
                    }
                })
                .collect();
            (dir, entries)
        })
        .collect()
}

/// Encode raw `OsStr` bytes as lowercase hex for lossless line-oriented witness spools.
pub(crate) fn encode_os_hex(os: &OsStr) -> String {
    let bytes = os.as_encoded_bytes();
    let mut out = String::with_capacity(bytes.len() * 2);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Decode lowercase hex back into a native `OsString`.
pub(crate) fn decode_os_hex(hex: &str) -> Result<OsString, String> {
    let raw = hex.as_bytes();
    if !raw.len().is_multiple_of(2) {
        return Err(format!("odd hex length: {}", raw.len()));
    }
    let mut bytes = Vec::with_capacity(raw.len() / 2);
    for pair in raw.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        bytes.push((hi << 4) | lo);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(OsString::from_vec(bytes))
    }
    #[cfg(not(unix))]
    {
        let s = String::from_utf8(bytes).map_err(|e| format!("invalid utf8 path bytes: {e}"))?;
        Ok(OsString::from(s))
    }
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex byte: {b}")),
    }
}

/// Compute logical comparison bytes read when `ComparisonRecipe::exact_bytes()` ran on a pair.
///
/// `exact_bytes()` evaluates `StatChecks::SIZE` before opening either file; if `paired_comparison`
/// contains `content_exact`, both sides had identical length `len` and were opened for chunked
/// comparison (64 KiB chunks). For equal files and files <= 64 KiB, logical bytes read is `2 * len`.
pub(crate) fn exact_comparison_bytes(entry: &EntryView<'_>) -> u64 {
    let ran_exact = entry
        .paired_comparison
        .present()
        .is_some_and(|pair| pair.content_exact.is_some());
    if !ran_exact {
        return 0;
    }
    let src_len = entry
        .source
        .observed()
        .flatten()
        .and_then(|s| s.attributes.present())
        .map_or(0, |m| m.len());
    src_len.saturating_mul(2)
}
