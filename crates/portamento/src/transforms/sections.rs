//! The three parts of a sample: every moving rotation, then translation, then scale.

use crate::bits;
use crate::bytes::Bytes;
use crate::header::Flags;
use crate::lanes::Lanes;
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
    /// How many fours of tracks it takes.
    pub fn fours(self) -> usize {
        self.tracks.div_ceil(4)
    }
}

impl Sections {
    /// The bytes of one track's range in a segment, and in the clip.
    const IN_SEGMENT: usize = 6;
    const IN_CLIP: usize = 24;

    pub fn new(rotations: Rotations, flags: Flags, moving: [usize; 3]) -> Self {
        let packed = [rotations == Rotations::Packed, flags.packed_translations(), flags.packed_scales()];
        Self { rotations, parts: std::array::from_fn(|n| Section { tracks: moving[n], packed: packed[n] }) }
    }

    /// How many fours of tracks all three take.
    pub fn fours(&self) -> usize {
        self.parts.iter().map(|part| part.fours()).sum()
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

    /// Where the ranges of a segment at `data` begin. Its formats come first.
    fn ranges_at(&self, data: usize) -> usize {
        (data + self.packed()).next_multiple_of(2)
    }

    /// Where the samples of a segment at `data` begin.
    pub fn samples_at(&self, data: usize, has_ranges: bool) -> usize {
        let ranges = if has_ranges { self.packed() * Self::IN_SEGMENT } else { 0 };
        (self.ranges_at(data) + ranges).next_multiple_of(4)
    }

    pub fn clip_ranges(&self, bytes: Bytes) -> Result<Vec<Range<3>>, Error> {
        let mut ranges = Vec::with_capacity(self.fours());
        let mut at = 0;
        for (n, part) in self.parts.iter().enumerate() {
            if !part.packed {
                ranges.resize(ranges.len() + part.fours(), Range::default());
                continue;
            }
            let read = if n == 0 { Range::of_components } else { Range::of_tracks };
            let size = part.tracks * Self::IN_CLIP;
            ranges.extend(bytes.slice(at, size)?.chunks(4 * Self::IN_CLIP).map(read));
            at += size;
        }
        Ok(ranges)
    }

    /// That every track of every segment is packed with a number of bits there can be.
    pub fn check(&self, timeline: &Timeline, raw_mark: u8) -> Result<(), Error> {
        let known = |bits: &[u8]| bits.iter().all(|bits| u32::from(*bits) <= bits::MOST || *bits == raw_mark);
        // What fills up the last four rotations is not a track, and can hold anything.
        let rotations = if self.parts[0].packed { self.parts[0].tracks } else { 0 };
        for segment in &timeline.segments {
            let formats = Bytes(timeline.bytes).slice(segment.data, self.packed())?;
            if !known(&formats[..rotations]) || !known(&formats[self.slots(0)..]) {
                return Err(Error::Inconsistent("a track is packed with an impossible number of bits"));
            }
        }
        Ok(())
    }

    /// How every four tracks are packed in one segment.
    pub fn packs(&self, timeline: &Timeline, segment: usize, raw_mark: u8, out: &mut [Pack<3>]) {
        let has_ranges = timeline.segments.len() > 1;
        let segment = &timeline.segments[segment];
        let mut formats = &timeline.bytes[segment.data..];
        let mut ranges = &timeline.bytes[self.ranges_at(segment.data)..];
        let mut out = out.iter_mut();
        for (n, part) in self.parts.iter().enumerate() {
            let mut at = if n == 0 { 0 } else { segment.starts[n - 1] };
            if !part.packed {
                let components = if n == 0 && self.rotations == Rotations::Whole { 4 } else { 3 };
                for (four, out) in out.by_ref().take(part.fours()).enumerate() {
                    let tracks = (part.tracks - four * 4).min(4) as u32;
                    let step = components * bits::WHOLE;
                    *out = Pack { at: std::array::from_fn(|n| at + n as u32 * step), raw: (1 << tracks) - 1, ..Pack::default() };
                    at += tracks * step;
                }
                continue;
            }
            let slots = self.slots(n);
            let (own_formats, own_ranges);
            (own_formats, formats) = formats.split_at(slots);
            (own_ranges, ranges) = ranges.split_at(if has_ranges { slots * Self::IN_SEGMENT } else { 0 });
            let mut own_ranges = own_ranges.chunks(4 * Self::IN_SEGMENT);
            let mut left = part.tracks;
            for (formats, out) in own_formats.chunks(4).zip(out.by_ref()) {
                let mut pack = Pack::default();
                for (n, bits) in formats.iter().take(left).enumerate() {
                    at += pack.set(n, at, *bits, raw_mark);
                }
                left = left.saturating_sub(4);
                if let Some(ranges) = own_ranges.next() {
                    pack.set_ranges(ranges, formats, n == 0);
                }
                *out = pack;
            }
        }
    }
}

impl Pack<3> {
    /// The range in a segment of up to four tracks: six bytes each, the least `x`, `y` and `z` and then the extents.
    /// They are stored one component of four tracks at a time, or one track at a time.
    fn set_ranges(&mut self, ranges: &[u8], formats: &[u8], by_component: bool) {
        let mut rows = [[0; 4]; 6];
        if by_component {
            rows.iter_mut().zip(ranges.chunks_exact(4)).for_each(|(row, bytes)| row.copy_from_slice(bytes));
        } else {
            for (n, track) in ranges.chunks_exact(6).enumerate() {
                rows.iter_mut().zip(track).for_each(|(row, byte)| row[n] = *byte);
            }
        }
        let byte = Lanes::splat(1.0 / 255.0);
        let [a, b, c, d, e, f] = rows.map(|row| Lanes::from_bytes(row) * byte);
        self.range = Range { min: [a, b, c], extent: [d, e, f] };
        // A track that holds still in the segment has its value here, in two bytes a component.
        for (n, _) in formats.iter().enumerate().filter(|(_, bits)| **bits == 0) {
            for c in 0..3 {
                let (one, two) = (rows[c * 2][n], rows[c * 2 + 1][n]);
                let value = if by_component { u16::from_be_bytes([one, two]) } else { u16::from_le_bytes([one, two]) };
                self.range.min[c].0[n] = f32::from(value) * (1.0 / 65535.0);
                self.range.extent[c].0[n] = 0.0;
            }
        }
    }
}
