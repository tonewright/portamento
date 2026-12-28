// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! The three parts of a sample: every moving rotation, then translation, then scale.

use crate::bits;
use crate::bytes::{first, floats, row, Bytes, WORD};
use crate::header::Flags;
use crate::lanes::{best, Baseline, Eight, Lanes, Processor, Work, WIDTH};
use crate::packed::{Pack, Range};
use crate::timeline::Timeline;
use crate::Error;

/// How rotations are stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Rotations {
    /// Four floats.
    #[default]
    Whole,
    /// Three floats, without `w`.
    WithoutW,
    /// Three packed components, without `w`.
    Packed,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Section {
    pub tracks: usize,
    pub packed: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Sections {
    pub rotations: Rotations,
    pub parts: [Section; 3],
}

impl Rotations {
    pub fn from_format(format: u32) -> Result<Self, Error> {
        match format {
            0 => Ok(Self::Whole),
            2 => Ok(Self::WithoutW),
            3 => Ok(Self::Packed),
            other => Err(Error::Rotation(other)),
        }
    }
}

impl Section {
    /// How many eights of tracks it takes.
    pub fn eights(self) -> usize {
        self.tracks.div_ceil(WIDTH)
    }
}

/// The numbers of a range: the least `x`, `y` and `z`, then their extents.
const LIMITS: usize = 6;

impl Sections {
    /// The bytes of one track's range in a segment, and in the clip.
    const IN_SEGMENT: usize = LIMITS;
    const IN_CLIP: usize = LIMITS * WORD;

    /// How many components of a part's tracks are stored.
    pub fn components(&self, part: usize) -> u32 {
        if part == 0 && self.rotations == Rotations::Whole { 4 } else { 3 }
    }

    /// Whether every segment's sample has room for the parts that are whole floats. Packed ones are counted by their
    /// formats.
    pub fn fit(&self, timeline: &Timeline) -> bool {
        timeline.segments.iter().all(|segment| {
            let [moved, scaled] = segment.starts;
            let sizes = [moved, scaled - moved, segment.pose_bits - scaled];
            let parts = self.parts.iter().zip(sizes).enumerate();
            parts.into_iter().all(|(n, (part, size))| part.packed || part.tracks as u64 * u64::from(self.components(n) * bits::WHOLE) <= u64::from(size))
        })
    }

    pub fn new(rotations: Rotations, flags: Flags, moving: [usize; 3]) -> Self {
        let packed = [rotations == Rotations::Packed, flags.packed_translations(), flags.packed_scales()];
        Self { rotations, parts: std::array::from_fn(|n| Section { tracks: moving[n], packed: packed[n] }) }
    }

    /// How many eights of tracks all three take.
    pub fn eights(&self) -> usize {
        self.parts.iter().map(|part| part.eights()).sum()
    }

    /// How many formats and ranges a segment has for a part. Rotations are always stored by fours.
    fn slots(&self, part: usize) -> usize {
        let Section { tracks, packed } = self.parts[part];
        match (packed, part) {
            (false, _) => 0,
            (true, 0) => tracks.next_multiple_of(4),
            (true, _) => tracks,
        }
    }

    /// How many packed tracks a segment describes.
    pub fn packed(&self) -> usize {
        (0..3).map(|part| self.slots(part)).sum()
    }

    /// Where the ranges of a segment at `data` begin. Its formats come first, and the ranges at an even place.
    fn ranges_at(&self, data: usize) -> usize {
        (data + self.packed()).next_multiple_of(2)
    }

    /// Where the samples of a segment at `data` begin.
    pub fn samples_at(&self, data: usize, has_ranges: bool) -> usize {
        let ranges = if has_ranges { self.packed() * Self::IN_SEGMENT } else { 0 };
        (self.ranges_at(data) + ranges).next_multiple_of(WORD)
    }

    /// Add the range over the whole clip of each eight tracks.
    pub fn clip_ranges(&self, bytes: Bytes, ranges: &mut Vec<Range<3>>) -> Result<(), Error> {
        ranges.reserve(self.eights());
        let mut at = 0;
        for (n, part) in self.parts.iter().enumerate() {
            if !part.packed {
                ranges.resize(ranges.len() + part.eights(), Range::default());
                continue;
            }
            let size = part.tracks * Self::IN_CLIP;
            let eights = bytes.slice(at, size)?.chunks(WIDTH * Self::IN_CLIP);
            if n == 0 {
                ranges.extend(eights.map(range_by_fours));
            } else {
                ranges.extend(eights.map(range_by_track));
            }
            at += size;
        }
        Ok(())
    }

    /// How every eight tracks are packed in one segment.
    pub fn packs(&self, timeline: &Timeline, segment: u32, raw_mark: u8, out: &mut [Pack<3>]) {
        best(Prepare { sections: self, timeline, segment, raw_mark, out });
    }
}

/// Up to eight tracks of `N` floats each, one float of up to four tracks after another.
#[inline(always)]
pub(super) fn by_fours<const N: usize>(bytes: &[u8]) -> [Eight; N] {
    const FOUR: usize = 4 * WORD;
    let (low, high) = bytes.split_at(bytes.len().min(N * FOUR));
    let half = |bytes: &[u8]| -> [[f32; 4]; N] {
        match bytes.as_chunks::<FOUR>().0.first_chunk::<N>() {
            Some(rows) => rows.map(|row| floats(&row)),
            None => {
                let mut rows = bytes.chunks_exact((bytes.len() / N).max(WORD));
                std::array::from_fn(|_| rows.next().map_or([0.0; 4], row))
            }
        }
    };
    joined(half(low), half(high))
}

/// Vectors of eight from their halves.
#[inline(always)]
fn joined<const N: usize>(low: [[f32; 4]; N], high: [[f32; 4]; N]) -> [Eight; N] {
    std::array::from_fn(|n| {
        let ([a, b, c, d], [e, f, g, h]) = (low[n], high[n]);
        Eight([a, b, c, d, e, f, g, h])
    })
}

#[inline(always)]
fn range_by_fours(bytes: &[u8]) -> Range<3> {
    let [x, y, z, to_x, to_y, to_z] = by_fours(bytes);
    Range { min: [x, y, z], extent: [to_x, to_y, to_z] }
}

#[inline(always)]
fn range_by_track(bytes: &[u8]) -> Range<3> {
    let (mut first, mut last) = ([[0.0; 4]; WIDTH], [[0.0; 4]; WIDTH]);
    let tracks = bytes.as_chunks::<{ Sections::IN_CLIP }>().0;
    for ((first, last), track) in first.iter_mut().zip(&mut last).zip(tracks) {
        // The two rows of four overlap, as there are six floats.
        (*first, *last) = (row(&track[..4 * WORD]), row(&track[2 * WORD..]));
    }
    let ([x, y, z, to_x], [_, _, to_y, to_z]) = (Baseline::components(first), Baseline::components(last));
    Range { min: [x, y, z], extent: [to_x, to_y, to_z] }
}

struct Prepare<'a> {
    sections: &'a Sections,
    timeline: &'a Timeline<'a>,
    segment: u32,
    raw_mark: u8,
    out: &'a mut [Pack<3>],
}

impl Work for Prepare<'_> {
    #[inline(always)]
    fn run<P: Processor>(self) {
        let Self { sections, timeline, segment, raw_mark, mut out } = self;
        let has_ranges = timeline.segments.len() > 1;
        let (bytes, data) = timeline.data(segment);
        let starts = timeline.segments[segment as usize].starts;
        let mut formats = &bytes[data..];
        let mut ranges = &bytes[sections.ranges_at(data)..];
        for (n, part) in sections.parts.iter().enumerate() {
            let mut at = if n == 0 { 0 } else { starts[n - 1] };
            let own;
            (own, out) = out.split_at_mut(part.eights());
            if !part.packed {
                for (eight, out) in own.iter_mut().enumerate() {
                    let tracks = part.tracks - eight * WIDTH;
                    let formats = std::array::from_fn(|n| if n < tracks { raw_mark } else { 0 });
                    *out = Pack::default();
                    at = out.set::<P>(at, sections.components(n), formats, raw_mark);
                }
                continue;
            }
            let slots = sections.slots(n);
            let (own_formats, own_ranges);
            (own_formats, formats) = formats.split_at(slots);
            (own_ranges, ranges) = ranges.split_at(if has_ranges { slots * Sections::IN_SEGMENT } else { 0 });
            let own_formats = &own_formats[..part.tracks];
            if n == 0 {
                fill::<P, true>(own, at, own_formats, own_ranges, raw_mark);
            } else {
                fill::<P, false>(own, at, own_formats, own_ranges, raw_mark);
            }
        }
    }
}

/// How the packed tracks of one part are, from bit `at` of a sample on. `ranges` is empty where the clip is one segment.
#[inline(always)]
fn fill<P: Processor, const BY_FOURS: bool>(out: &mut [Pack<3>], mut at: u32, formats: &[u8], ranges: &[u8], raw_mark: u8) {
    let mut ranges = ranges.chunks(WIDTH * Sections::IN_SEGMENT);
    for (formats, out) in formats.chunks(WIDTH).zip(out) {
        let formats = first(formats);
        at = out.set::<P>(at, 3, formats, raw_mark);
        out.range = ranges.next().map_or_else(Range::default, |ranges| segment_range::<P, BY_FOURS>(ranges, formats));
    }
}

/// The range in a segment of up to eight tracks: six bytes each, the least `x`, `y` and `z` and then the extents. They are
/// stored one component of four tracks at a time, or one track at a time.
#[inline(always)]
fn segment_range<P: Processor, const BY_FOURS: bool>(ranges: &[u8], formats: [u8; WIDTH]) -> Range<3> {
    let mut bytes = [[0; WIDTH]; LIMITS];
    if BY_FOURS {
        let fours = ranges.as_chunks::<4>().0;
        let low: &[[u8; 4]; LIMITS] = fours.first_chunk().unwrap_or(&[[0; 4]; LIMITS]);
        let high: &[[u8; 4]; LIMITS] = fours.last_chunk().unwrap_or(low);
        for n in 0..LIMITS {
            bytes[n] = (u64::from(u32::from_le_bytes(low[n])) | u64::from(u32::from_le_bytes(high[n])) << 32).to_le_bytes();
        }
    } else {
        for (n, track) in ranges.as_chunks::<LIMITS>().0.iter().enumerate().take(WIDTH) {
            for row in 0..LIMITS {
                bytes[row][n] = track[row];
            }
        }
    }
    let mut rows = [Lanes::<P>::splat(0.0); LIMITS];
    for n in 0..LIMITS {
        rows[n] = Lanes::from_bytes(bytes[n]);
    }
    // A track that holds still in the segment has its value here instead, in two bytes a component.
    let still = Lanes::from_bytes(formats).is_zero();
    let byte = Lanes::splat(1.0 / f32::from(u8::MAX));
    let mut range = Range::default();
    for c in 0..3 {
        let (high, low) = if BY_FOURS { (rows[c * 2], rows[c * 2 + 1]) } else { (rows[c * 2 + 1], rows[c * 2]) };
        let value = (high * Lanes::splat(256.0) + low) * Lanes::splat(1.0 / f32::from(u16::MAX));
        range.min[c] = (rows[c] * byte).or_where(still, value).0;
        range.extent[c] = (rows[c + 3] * byte).or_where(still, Lanes::splat(0.0)).0;
    }
    range
}
