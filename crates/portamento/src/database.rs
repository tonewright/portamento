// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::bytes::Bytes;
use crate::header::{fnv1a, Version};
use crate::Error;

/// Samples that were split from their tracks, least important first, so a game can load them later or never.
///
/// One database can serve many buffers of tracks. Without a tier of it, tracks still play, from the samples left.
#[derive(Debug)]
pub struct Database<'a> {
    /// For each buffer, its hash and where its segments begin in the database's table.
    clips: &'a [u8],
    /// The samples each segment has in each tier, by the segment's place in that table.
    segments: Vec<(u32, [Tier; 2])>,
    pub(crate) bulk: [&'a [u8]; 2],
}

/// Where a database's samples are. The tier of medium importance comes first, then the lowest.
#[derive(Clone, Copy, Debug)]
pub enum Bulk<'a> {
    /// Inside the database's own buffer.
    Inline,
    /// Both tiers in a row, the second at a multiple of four bytes.
    Joined(&'a [u8]),
    /// Each tier alone, or `None` for one that is not loaded.
    Apart([Option<&'a [u8]>; 2]),
}

/// One segment's samples in one tier: a bit for each, the first in the highest, and where they begin.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tier {
    pub kept: u32,
    pub at: u32,
}

impl<'a> Database<'a> {
    const TAG: u32 = 0xac11_db01;
    /// The size and the hash come first, and offsets count from after them.
    const START: usize = 8;
    /// The flag of a database with its samples inside.
    const IS_INLINE: u32 = 1;
    /// The size of the header from there on.
    const HEADER: usize = 56;
    /// The entry that opens a buffer's rows in the table, and the size of each row.
    const CLIP: u32 = 8;
    const SEGMENT: u32 = 16;
    /// The sizes of the rows of the list of buffers, and of a chunk's segments.
    const CLIP_ROW: usize = 8;
    const SEGMENT_ROW: usize = 20;

    /// Open a database whose samples are in `bulk`.
    pub fn read(bytes: &'a [u8], bulk: Bulk<'a>) -> Result<Self, Error> {
        let [size, _hash, tag, version] = Bytes(bytes).u32s(0)?;
        if tag != Self::TAG {
            return Err(Error::Tag(tag));
        }
        let (version, flags) = (version as u16, version >> 16);
        if !Version::has_databases(version) {
            return Err(Error::Version(version));
        }
        let bytes = Bytes(Bytes(bytes).slice(0, size as usize)?).from(Self::START)?;
        let [medium, low, _most, clips, segments, clip_table] = bytes.u32s(8)?;
        let [medium_size, low_size, medium_at, low_at] = bytes.u32s(32)?.map(|n| n as usize);
        let sizes = [medium_size, low_size];
        let bulk = match bulk {
            Bulk::Inline if flags & Self::IS_INLINE == 0 => {
                return Err(Error::Inconsistent("the database's samples are not in it"));
            }
            Bulk::Inline => [Some(bytes.slice(medium_at, medium_size)?), Some(bytes.slice(low_at, low_size)?)],
            Bulk::Joined(all) => {
                let second = medium_size.next_multiple_of(4);
                [Some(Bytes(all).slice(0, medium_size)?), Some(Bytes(all).slice(if low_size > 0 { second } else { 0 }, low_size)?)]
            }
            Bulk::Apart(tiers) => {
                for (tier, size) in tiers.iter().zip(sizes) {
                    if tier.is_some_and(|tier| tier.len() < size) {
                        return Err(Error::Truncated);
                    }
                }
                tiers
            }
        };

        let clips = bytes.slice(clip_table as usize, (clips as usize).checked_mul(Self::CLIP_ROW).ok_or(Error::Truncated)?)?;
        let held: usize = bulk.iter().flatten().map(|bulk| bulk.len() / Self::SEGMENT_ROW).sum();
        let most = (segments as usize).saturating_mul(2).min(held);
        let mut rows: Vec<(u32, [Tier; 2])> = Vec::new();
        let mut chunk_row = Self::HEADER;
        for (tier, chunks) in [medium, low].into_iter().enumerate() {
            for _ in 0..chunks {
                let [_size, at] = bytes.u32s(chunk_row)?;
                chunk_row += 8;
                let Some(bulk) = bulk[tier] else { continue };
                let chunk = Bytes(bulk).from(at as usize)?;
                let [_index, _size, count] = chunk.u32s(0)?;
                let chunk = chunk.slice(12, (count as usize).checked_mul(Self::SEGMENT_ROW).ok_or(Error::Truncated)?)?;
                // Before memory is taken, as chunks that lie over each other could name the same rows again and again.
                if rows.len() + count as usize > most {
                    return Err(Error::Inconsistent("the database has more segments than it says"));
                }
                rows.reserve(count as usize);
                for row in chunk.chunks_exact(Self::SEGMENT_ROW) {
                    let [_hash, kept, samples, _clip, segment] = Bytes(row).u32s(0)?;
                    let mut tiers = [Tier::default(); 2];
                    tiers[tier] = Tier { kept, at: samples };
                    rows.push((segment, tiers));
                }
            }
        }
        rows.sort_unstable_by_key(|(segment, _)| *segment);
        // A segment with samples in both tiers has two rows.
        rows.dedup_by(|second, first| {
            let same = second.0 == first.0;
            if same {
                for (tier, other) in first.1.iter_mut().zip(second.1) {
                    if tier.kept == 0 {
                        *tier = other;
                    }
                }
            }
            same
        });
        Ok(Self { clips, segments: rows, bulk: bulk.map(Option::unwrap_or_default) })
    }

    /// Whether the hash of the database's own buffer is that of its content.
    pub fn verify(bytes: &[u8]) -> bool {
        let Ok([size, hash]) = Bytes(bytes).u32s(0) else { return false };
        bytes.get(Self::START..size as usize).is_some_and(|content| fnv1a(content) == hash)
    }

    pub(crate) fn holds(&self, clip: u32, hash: u32) -> bool {
        self.clips.chunks_exact(Self::CLIP_ROW).any(|row| Bytes(row).u32s(0) == Ok([hash, clip]))
    }

    pub(crate) fn tiers(&self, clip: u32, segment: u32) -> [Tier; 2] {
        let row = clip.wrapping_add(Self::CLIP).wrapping_add(segment.wrapping_mul(Self::SEGMENT));
        self.segments.binary_search_by_key(&row, |s| s.0).map_or_else(|_| Default::default(), |n| self.segments[n].1)
    }
}
