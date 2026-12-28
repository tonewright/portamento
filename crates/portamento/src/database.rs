// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::bytes::{Bytes, SEAL, WORD};
use crate::{Error, Version};

/// Samples that were split from their tracks, least important first, so a game can load them later or never.
///
/// One database can serve many buffers of tracks. Without a tier of it, tracks still play, from the samples left.
///
/// Reading tracks takes from it what they need, so it can be dropped then. To play with a tier that was loaded later, read
/// the database and the tracks again.
#[derive(Clone, Debug)]
pub struct Database<'a> {
    /// For each buffer, where its segments begin in the database's table, and its hash.
    clips: Vec<(u32, u32)>,
    /// The samples each segment has in each tier, by the segment's place in that table.
    segments: Vec<(u32, [Tier; 2])>,
    pub(crate) bulk: [&'a [u8]; 2],
}

/// What a database says of itself, which its samples need not be loaded for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DatabaseHeader {
    /// The size of the buffer in bytes, with the samples if they are in it.
    pub size: usize,
    /// The version of the format.
    pub version: Version,
    /// Whether the samples are in the buffer, for [`Bulk::Inline`].
    pub is_inline: bool,
    /// The size of the samples of medium importance in bytes. Zero if there are none.
    pub medium: usize,
    /// The size of the samples of the lowest importance in bytes. Zero if there are none.
    pub lowest: usize,
}

/// Where a database's samples are.
#[derive(Clone, Copy, Debug)]
pub enum Bulk<'a> {
    /// Inside the database's own buffer.
    Inline,
    /// Those of medium importance, then the lowest at the next multiple of four bytes.
    Joined(&'a [u8]),
    /// Each in a buffer of its own, or `None` for those that are not loaded.
    Apart {
        /// The samples of medium importance.
        medium: Option<&'a [u8]>,
        /// The samples of the lowest importance.
        lowest: Option<&'a [u8]>,
    },
}

/// One segment's samples in one tier: a bit for each, the first in the highest, and where they begin.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tier {
    pub kept: u32,
    pub at: u32,
}

impl DatabaseHeader {
    const TAG: u32 = 0xac11_db01;
    /// Its size.
    const END: usize = 64;

    /// Read the header at the start of `bytes`. Nothing after it is looked at.
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        Fields::read(bytes).map(|fields| fields.header)
    }
}

/// The whole header, as it is stored. Offsets count from after the seal.
struct Fields {
    header: DatabaseHeader,
    /// For each tier, how many chunks its samples are in, and where they are if they are in the buffer.
    chunks: [u32; 2],
    at: [usize; 2],
    clips: usize,
    segments: usize,
    clip_table: usize,
}

impl Fields {
    fn read(bytes: &[u8]) -> Result<Self, Error> {
        let [size, _hash, tag, version, medium_chunks, lowest_chunks, _most, clips, segments, clip_table, medium, lowest, medium_at, lowest_at] =
            Bytes(Bytes(bytes).slice(0, DatabaseHeader::END)?).u32s(0)?;
        if tag != DatabaseHeader::TAG {
            return Err(Error::Tag(tag));
        }
        let (version, is_inline) = (Version(version as u16), version >> 16 & 1 != 0);
        if !version.is_known() {
            return Err(Error::Version(version));
        }
        Ok(Self {
            header: DatabaseHeader { size: size as usize, version, is_inline, medium: medium as usize, lowest: lowest as usize },
            chunks: [medium_chunks, lowest_chunks],
            at: [medium_at as usize, lowest_at as usize],
            clips: clips as usize,
            segments: segments as usize,
            clip_table: clip_table as usize,
        })
    }
}

impl<'a> Database<'a> {
    /// The entry that opens a buffer's rows in the table, and the size of each row.
    const CLIP: u32 = 8;
    /// The size of a segment's row in the table.
    const SEGMENT: u32 = 16;
    /// The rows of the list of buffers, and of the list of chunks.
    const CLIP_ROW: usize = 2 * WORD;
    const CHUNK_ROW: usize = 2 * WORD;
    /// What begins a chunk, and the row it has for each segment.
    const CHUNK_HEADER: usize = 3 * WORD;
    const SEGMENT_ROW: usize = 5 * WORD;

    /// Open a database whose samples are in `bulk`.
    pub fn read(bytes: &'a [u8], bulk: Bulk<'a>) -> Result<Self, Error> {
        let Fields { header, chunks, at, clips, segments, clip_table } = Fields::read(bytes)?;
        let bytes = Bytes(Bytes(bytes).slice(0, header.size)?).from(SEAL)?;
        let sizes = [header.medium, header.lowest];
        // A tier without samples has no place.
        let part = |bytes: Bytes<'a>, at: usize, size: usize| if size == 0 { Ok(&[][..]) } else { bytes.slice(at, size) };
        let bulk = match bulk {
            Bulk::Inline if !header.is_inline => return Err(Error::Inconsistent("the database's samples are not in it")),
            Bulk::Inline => [Some(part(bytes, at[0], sizes[0])?), Some(part(bytes, at[1], sizes[1])?)],
            Bulk::Joined(all) => {
                [Some(part(Bytes(all), 0, sizes[0])?), Some(part(Bytes(all), sizes[0].next_multiple_of(WORD), sizes[1])?)]
            }
            Bulk::Apart { medium, lowest } => {
                let tiers = [medium, lowest];
                if tiers.iter().zip(sizes).any(|(tier, size)| tier.is_some_and(|tier| tier.len() < size)) {
                    return Err(Error::Truncated);
                }
                tiers
            }
        };

        let clips = bytes.rows(clip_table, clips, Self::CLIP_ROW)?.chunks_exact(Self::CLIP_ROW);
        let clips = clips.map(|row| Bytes(row).u32s(0).map(|[hash, clip]| (clip, hash)));
        let mut clips = clips.collect::<Result<Vec<_>, _>>()?;
        clips.sort_unstable();

        // A segment has a row for each tier at most, and each row is somewhere in the samples.
        let held: usize = bulk.iter().flatten().map(|bulk| bulk.len() / Self::SEGMENT_ROW).sum();
        let most = segments.saturating_mul(2).min(held);
        let mut rows: Vec<(u32, [Tier; 2])> = Vec::new();
        let mut chunk_row = DatabaseHeader::END - SEAL;
        for (tier, chunks) in chunks.into_iter().enumerate() {
            for _ in 0..chunks {
                let [_size, at] = bytes.u32s(chunk_row)?;
                chunk_row += Self::CHUNK_ROW;
                let Some(bulk) = bulk[tier] else { continue };
                let chunk = Bytes(bulk).from(at as usize)?;
                let [_index, _size, count] = chunk.u32s(0)?;
                let chunk = chunk.rows(Self::CHUNK_HEADER, count as usize, Self::SEGMENT_ROW)?;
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

    pub(crate) fn holds(&self, clip: u32, hash: u32) -> bool {
        self.clips.binary_search(&(clip, hash)).is_ok()
    }

    /// What the tiers hold of each segment of a buffer, one after another.
    pub(crate) fn tiers(&self, clip: u32) -> impl Iterator<Item = [Tier; 2]> + '_ {
        let mut row = clip.wrapping_add(Self::CLIP);
        // The rows are in order, so only the first has to be looked for.
        let mut rows = self.segments[self.segments.partition_point(|segment| segment.0 < row)..].iter().peekable();
        std::iter::from_fn(move || {
            while rows.next_if(|segment| segment.0 < row).is_some() {}
            let tiers = rows.next_if(|segment| segment.0 == row).map_or_else(Default::default, |segment| segment.1);
            row = row.wrapping_add(Self::SEGMENT);
            Some(tiers)
        })
    }
}
