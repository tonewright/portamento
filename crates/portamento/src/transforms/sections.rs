// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! The three parts of a sample: every moving rotation, then translation, then scale.

use crate::bits;
use crate::bytes::{row, Bytes, WORD};
use crate::header::Flags;
use crate::lanes::{best, Eight, Lanes, Processor, Work, WIDTH};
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

    /// The bits of a track's whole floats in a part.
    fn whole_bits(&self, part: usize) -> u32 {
        let components = if part == 0 && self.rotations == Rotations::Whole { 4 } else { 3 };
        components * bits::WHOLE
    }

    /// Whether every segment's sample has room for the parts that are whole floats. Packed ones are counted by their
    /// formats.
    pub fn fit(&self, timeline: &Timeline) -> bool {
        timeline.segments.iter().all(|segment| {
            let [moved, scaled] = segment.starts;
            let sizes = [moved, scaled - moved, segment.pose_bits - scaled];
            let parts = self.parts.iter().zip(sizes).enumerate();
            parts.into_iter().all(|(n, (part, size))| part.packed || part.tracks as u64 * u64::from(self.whole_bits(n)) <= u64::from(size))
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

    pub fn clip_ranges(&self, bytes: Bytes) -> Result<Vec<Range<3>>, Error> {
        let mut ranges = Vec::with_capacity(self.eights());
        let mut at = 0;
        for (n, part) in self.parts.iter().enumerate() {
            if !part.packed {
                ranges.resize(ranges.len() + part.eights(), Range::default());
                continue;
            }
            let size = part.tracks * Self::IN_CLIP;
            ranges.extend(bytes.slice(at, size)?.chunks(WIDTH * Self::IN_CLIP).map(if n == 0 { range_by_fours } else { range_by_track }));
            at += size;
        }
        Ok(ranges)
    }

    /// How every eight tracks are packed in one segment.
    pub fn packs(&self, timeline: &Timeline, segment: u32, raw_mark: u8, out: &mut [Pack<3>]) {
        best(Prepare { sections: self, timeline, segment, raw_mark, out });
    }
}

/// Up to eight tracks of `N` floats each, one float of up to four tracks after another.
pub(super) fn by_fours<const N: usize>(bytes: &[u8]) -> [Eight; N] {
    let mut floats = [Eight::default(); N];
    for (half, four) in bytes.chunks(4 * N * WORD).enumerate() {
        for (eight, bytes) in floats.iter_mut().zip(four.chunks_exact(four.len() / N)) {
            eight.0[half * 4..][..4].copy_from_slice(&row(bytes));
        }
    }
    floats
}

fn range_by_fours(bytes: &[u8]) -> Range<3> {
    let [x, y, z, to_x, to_y, to_z] = by_fours(bytes);
    Range { min: [x, y, z], extent: [to_x, to_y, to_z] }
}

fn range_by_track(bytes: &[u8]) -> Range<3> {
    let mut range = Range::default();
    for (n, track) in bytes.chunks_exact(Sections::IN_CLIP).enumerate() {
        let (min, extent) = track.split_at(Sections::IN_CLIP / 2);
        for ((into, from), (to, extent)) in range.min.iter_mut().zip(row(min)).zip(range.extent.iter_mut().zip(row(extent))) {
            (into.0[n], to.0[n]) = (from, extent);
        }
    }
    range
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
                let step = sections.whole_bits(n);
                for (eight, out) in own.iter_mut().enumerate() {
                    let tracks = (part.tracks - eight * WIDTH).min(WIDTH) as u32;
                    *out = Pack { at: std::array::from_fn(|n| at.wrapping_add(n as u32 * step)), raw: ((1u32 << tracks) - 1) as u8, ..Pack::default() };
                    at = at.wrapping_add(tracks * step);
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
fn fill<P: Processor, const BY_COMPONENT: bool>(out: &mut [Pack<3>], mut at: u32, formats: &[u8], ranges: &[u8], raw_mark: u8) {
    let mut ranges = ranges.chunks(WIDTH * Sections::IN_SEGMENT);
    for (formats, out) in formats.chunks(WIDTH).zip(out) {
        let formats = eight(formats);
        at = out.set::<P>(at, formats, raw_mark);
        out.range = ranges.next().map_or_else(Range::default, |ranges| segment_range::<P, BY_COMPONENT>(ranges, formats));
    }
}

/// Up to eight bytes, with zeros after them.
#[inline(always)]
fn eight(bytes: &[u8]) -> [u8; WIDTH] {
    bytes.first_chunk().copied().unwrap_or_else(|| std::array::from_fn(|n| bytes.get(n).copied().unwrap_or(0)))
}

/// The range in a segment of up to eight tracks: six bytes each, the least `x`, `y` and `z` and then the extents. They are
/// stored one component of four tracks at a time, or one track at a time.
#[inline(always)]
fn segment_range<P: Processor, const BY_COMPONENT: bool>(ranges: &[u8], formats: [u8; WIDTH]) -> Range<3> {
    let rows: [Lanes<P>; 6] = if BY_COMPONENT {
        let fours = ranges.as_chunks::<4>().0;
        let low: &[[u8; 4]; 6] = fours.first_chunk().unwrap_or(&[[0; 4]; 6]);
        let high: &[[u8; 4]; 6] = fours.last_chunk().unwrap_or(low);
        std::array::from_fn(|n| {
            let halves = u64::from(u32::from_le_bytes(low[n])) | u64::from(u32::from_le_bytes(high[n])) << 32;
            Lanes::from_bytes(halves.to_le_bytes())
        })
    } else {
        let tracks = ranges.as_chunks::<6>().0;
        std::array::from_fn(|row| Lanes::from_bytes(std::array::from_fn(|n| tracks.get(n).map_or(0, |track| track[row]))))
    };
    // A track that holds still in the segment has its value here instead, in two bytes a component.
    let still = Lanes::from_bytes(formats).is_zero();
    let value = |c: usize| {
        let (high, low) = if BY_COMPONENT { (rows[c * 2], rows[c * 2 + 1]) } else { (rows[c * 2 + 1], rows[c * 2]) };
        (high * Lanes::splat(256.0) + low) * Lanes::splat(1.0 / f32::from(u16::MAX))
    };
    let byte = Lanes::splat(1.0 / f32::from(u8::MAX));
    Range {
        min: std::array::from_fn(|c| (rows[c] * byte).or_where(still, value(c)).0),
        extent: std::array::from_fn(|c| (rows[c + 3] * byte).or_where(still, Lanes::splat(0.0)).0),
    }
}
