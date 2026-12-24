use crate::rng::{SplitMix64, derive};
use crate::spec::ContentKind;
use serde::{Deserialize, Serialize};

pub const BUFFER_BYTES: usize = 64 * 1024;
pub const BLOCK_BYTES: u64 = 4096;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub offset: u64,
    pub length: u64,
}
impl Range {
    pub fn end(self) -> Option<u64> {
        self.offset.checked_add(self.length)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Payload {
    pub kind: ContentKind,
    pub seed: u64,
    pub common_header_bytes: u64,
    /// Sorted non-overlapping source writes; outside is logical zero/hole.
    pub written: Vec<Range>,
}

impl Payload {
    pub fn new(kind: ContentKind, seed: u64, size: u64, header: u64) -> Self {
        let written = match kind {
            ContentKind::AllHole => Vec::new(),
            ContentKind::Sparse if size >= 12288 => vec![
                Range {
                    offset: 0,
                    length: 4096,
                },
                Range {
                    offset: size - 4096,
                    length: 4096,
                },
            ],
            _ if size != 0 => vec![Range {
                offset: 0,
                length: size,
            }],
            _ => Vec::new(),
        };
        Self {
            kind,
            seed,
            common_header_bytes: header.min(size),
            written,
        }
    }

    /// Deterministic random access; bounded caller-owned output, no whole-file buffer.
    pub fn render(&self, offset: u64, out: &mut [u8]) {
        out.fill(0);
        for range in &self.written {
            let start = offset.max(range.offset);
            let end = (offset + out.len() as u64).min(range.offset + range.length);
            if start >= end {
                continue;
            }
            let slice = &mut out[(start - offset) as usize..(end - offset) as usize];
            match self.kind {
                ContentKind::AllHole | ContentKind::ZeroAllocated => {}
                ContentKind::Repeated => {
                    let pattern = b"diff-dirs repeated payload v1\n";
                    for (i, b) in slice.iter_mut().enumerate() {
                        *b = pattern[((start as usize).wrapping_add(i)) % pattern.len()];
                    }
                }
                _ => {
                    let mut at = start;
                    while at < end {
                        let block = at / BLOCK_BYTES;
                        let block_offset = (at % BLOCK_BYTES) as usize;
                        let count = ((end - at) as usize).min(BLOCK_BYTES as usize - block_offset);
                        let common =
                            self.kind == ContentKind::CommonHeader && at < self.common_header_bytes;
                        let seed = if common {
                            0x636f6d6d6f6e7631
                        } else {
                            self.seed
                        };
                        let mut rng =
                            SplitMix64(derive(seed, &["payload-block", &block.to_string()]));
                        // Explicit LE words, including words preceding a seek offset.
                        let mut bytes = [0u8; BLOCK_BYTES as usize];
                        for chunk in bytes.as_chunks_mut::<8>().0 {
                            chunk.copy_from_slice(&rng.next_u64().to_le_bytes());
                        }
                        let count = if common {
                            count.min((self.common_header_bytes - at) as usize)
                        } else {
                            count
                        };
                        let dest = (at - offset) as usize;
                        out[dest..dest + count]
                            .copy_from_slice(&bytes[block_offset..block_offset + count]);
                        at += count as u64;
                    }
                }
            }
        }
    }
}
