//! Correspondence specimens built on `diff-dirs` `0.13.0` RFC2 seams:
//! - [`pick_two`]: multi-drive field survey with dense carrier, sparse base-retiring
//!   reader (keeping the 22-line `CoordFoldFrame` DFS stack in example code),
//!   post-unplug `seed_leaves` supplement construction, and decisive-unknown Round 2
//!   focused manifest queries (`DeclaredDirectory::Focused`).
//! - [`linker`]: multi-layer peer directory linker using [`diff_dirs_tree_api::Walker::bind_peers`],
//!   sparse slot-cursor [`diff_dirs_tree_api::GroupVisit::correspondences_with`] with a
//!   reused [`diff_dirs_tree_api::CorrespondenceScratch`], shadow conflict detection,
//!   missing-member completeness semantics, and contested-only Round 2 `exact_bytes()`
//!   resolution over `DeclaredDirectory::Focused`.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use diff_dirs_tree_api::{
    DeclaredDirectory, DeclaredRole, DirectoryManifest, EntryView, FocusedEntry,
};

pub mod linker;
pub mod pick_two;

/// Build a [`diff_dirs_tree_api::DirectoryInput::Manifest`] map using
/// [`DeclaredDirectory::Focused`] covering every requested leaf path as
/// [`FocusedEntry::endpoint`] and all of its ancestor prefixes as
/// [`FocusedEntry::route_only`].
///
/// Every entry requests both source and target lookup (`source_requested: true`,
/// `target_requested: true`) and is deduplicated in native byte order per directory.
pub fn build_focused_manifest(paths: impl IntoIterator<Item = PathBuf>) -> DirectoryManifest {
    let mut per_dir: BTreeMap<PathBuf, BTreeMap<Vec<u8>, (OsString, DeclaredRole)>> =
        BTreeMap::new();

    for path in paths {
        let comps: Vec<OsString> = path
            .components()
            .map(|c| c.as_os_str().to_os_string())
            .collect();
        let last_idx = comps.len().saturating_sub(1);
        let mut cur = PathBuf::new();
        for (idx, name) in comps.into_iter().enumerate() {
            let role = if idx == last_idx {
                DeclaredRole::Endpoint
            } else {
                DeclaredRole::RouteOnly
            };
            let key = name.as_encoded_bytes().to_vec();
            per_dir
                .entry(cur.clone())
                .or_default()
                .entry(key)
                .and_modify(|(_, existing_role)| {
                    if role == DeclaredRole::Endpoint {
                        *existing_role = DeclaredRole::Endpoint;
                    }
                })
                .or_insert_with(|| (name.clone(), role));
            cur.push(name);
        }
    }

    DirectoryManifest::new(
        per_dir
            .into_iter()
            .map(|(dir, entries_map)| {
                let entries = entries_map
                    .into_values()
                    .map(|(name, role)| match role {
                        DeclaredRole::Endpoint => FocusedEntry::endpoint(name, true, true),
                        DeclaredRole::RouteOnly => FocusedEntry::route_only(name, true, true),
                    })
                    .collect();
                (dir, DeclaredDirectory::Focused(entries))
            })
            .collect(),
    )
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
