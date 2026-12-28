// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tracks of one to four floats: curves, colours, whatever a game animates beside its bones.

use crate::bits;
use crate::bytes::{floats, Bytes};
use crate::lanes::{Baseline, Eight, Lanes, WIDTH};
use crate::packed::{Pack, Range};
use crate::timeline::{Key, Layout, Recent, Span, Timeline};
use crate::{Database, Error, Header, Kind};

/// A clip of float tracks, read and checked, whose samples are still packed.
#[derive(Debug)]
pub struct Floats<'a> {
    header: Header,
    /// The floats of each track.
    width: usize,
    /// The values of what does not move.
    still: Vec<f32>,
    /// Which float of a pose each moving one is.
    moving: Vec<u32>,
    /// The range of each eight moving floats.
    ranges: Vec<Range<1>>,
    formats: Formats,
    /// None where there is nothing to decode.
    timeline: Option<Timeline<'a>>,
}

/// Where the number of bits of each moving float is.
#[derive(Debug)]
enum Formats {
    /// The same in every sample.
    Fixed(Vec<u8>),
    /// One byte each at the start of a segment, which names a rate.
    BySegment,
}

/// What reading one of the two layouts finds.
struct Parts<'a> {
    still: Vec<f32>,
    moving: Vec<u32>,
    ranges: Vec<Range<1>>,
    formats: Formats,
    timeline: Timeline<'a>,
}

impl<'a> Floats<'a> {
    /// Read a buffer of float tracks, and `database` if part of them was split into one.
    pub fn read(bytes: &'a [u8], database: Option<&Database<'a>>) -> Result<Self, Error> {
        let header = Header::read(bytes)?;
        let Kind::Floats(width) = header.kind else { return Err(Error::Kind(Header::TRANSFORM)) };
        let bytes = Bytes(bytes).slice(0, header.size)?;
        let width = usize::from(width);
        if header.tracks == 0 || header.samples == 0 {
            Bytes(bytes).slice(0, header.tracks)?;
            let (still, formats) = (vec![0.0; header.tracks * width], Formats::Fixed(Vec::new()));
            return Ok(Self { header, width, still, moving: Vec::new(), ranges: Vec::new(), formats, timeline: None });
        }
        let source = Bytes(bytes).from(Header::END)?;
        let parts = if header.has_database() { split(&header, source, database)? } else { whole(&header, source, width)? };
        let Parts { still, moving, ranges, formats, timeline } = parts;
        Ok(Self { header, width, still, moving, ranges, formats, timeline: Some(timeline) })
    }

    /// What the buffer says of itself.
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// The floats of each track, one to four.
    pub fn width(&self) -> usize {
        self.width
    }

    /// How many floats a pose has: those of the first track, then those of the next.
    pub fn values(&self) -> usize {
        self.still.len()
    }

    /// Something to decode poses with. It remembers the samples it decoded last, so keep one for as long as the clip
    /// plays.
    pub fn player(&self) -> Player<'_, 'a> {
        let eights = self.ranges.len();
        Player { clip: self, packs: vec![Pack::default(); eights], segment: None, recent: Recent::new(eights) }
    }

    /// How the moving floats are packed in one segment.
    fn packs(&self, timeline: &Timeline, segment: usize, out: &mut [Pack<1>]) {
        let (named, rates) = match &self.formats {
            Formats::Fixed(bits) => (bits.as_slice(), None),
            Formats::BySegment => (&timeline.bytes[timeline.segments[segment].data..], Some(self.header.version.rates())),
        };
        let mut at = 0;
        for (out, named) in out.iter_mut().zip(named[..self.moving.len()].chunks(WIDTH)) {
            let bits = std::array::from_fn(|n| {
                named.get(n).map_or(0, |named| rates.map_or(*named, |rates| rates.get(usize::from(*named)).copied().unwrap_or(0)))
            });
            at = out.set::<Baseline>(at, bits, bits::WHOLE as u8);
        }
    }
}

/// The usual layout: every sample of every track in one run, and one number of bits a track.
fn whole<'a>(header: &Header, source: Bytes<'a>, width: usize) -> Result<Parts<'a>, Error> {
    let [pose_bits, named, constants, ranges, samples] = source.u32s(0)?;
    let named = source.slice(named as usize, header.tracks)?;
    let rates = header.version.rates();
    let mut still = vec![0.0; header.tracks * width];
    let values = still.len();
    let (mut moving, mut fixed, mut limits) = (Vec::with_capacity(values), Vec::with_capacity(values), Vec::with_capacity(values));
    let mut constants = Values(source.from(constants as usize)?.0);
    let mut ranges = Values(source.from(ranges as usize)?.0);
    for (track, named) in named.iter().enumerate() {
        let bits = rates.get(usize::from(*named)).copied();
        let bits = bits.ok_or(Error::Inconsistent("a track is packed with an impossible number of bits"))?;
        let of_track = track * width..(track + 1) * width;
        if bits == 0 {
            still[of_track].iter_mut().zip(constants.take(width)?).for_each(|(to, value)| *to = value);
            continue;
        }
        moving.extend(of_track.map(|n| n as u32));
        fixed.resize(moving.len(), bits);
        if u32::from(bits) == bits::WHOLE {
            limits.resize(moving.len(), [0.0, 1.0]);
        } else {
            let (least, extents) = (ranges.take(width)?, ranges.take(width)?);
            limits.extend(least.zip(extents).map(|(min, extent)| [min, extent]));
        }
    }
    let timeline = Timeline::plain(header, source.0, samples as usize, pose_bits)?;
    Ok(Parts { still, moving, ranges: by_eights(&limits), formats: Formats::Fixed(fixed), timeline })
}

/// HoYoverse's layout for tracks with a database: segments as transform tracks have, and two bits a track to say whether
/// it moves.
fn split<'a>(header: &Header, source: Bytes<'a>, database: Option<&Database<'a>>) -> Result<Parts<'a>, Error> {
    const SIZE: usize = 28;
    if header.kind != Kind::Floats(1) {
        return Err(Error::Inconsistent("only tracks of one float can have a database"));
    }
    let [formats, segments, headers, kinds, database_row, constants, ranges] = source.u32s(0)?.map(|n| n as usize);
    let kinds = source.slice(kinds, header.tracks.div_ceil(16) * 4)?;
    let kinds = kinds.chunks_exact(4).flat_map(|word| {
        let word = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
        (0..16).map(move |n| word >> (30 - 2 * n) & 3)
    });
    let mut still = vec![0.0; header.tracks];
    let (mut moving, mut limits) = (Vec::with_capacity(header.tracks), Vec::with_capacity(header.tracks));
    let mut constants = Values(source.from(constants)?.0);
    let mut ranges = Values(source.from(ranges)?.0);
    for (track, (to, kind)) in still.iter_mut().zip(kinds).enumerate() {
        match kind {
            0 => {}
            1 => constants.take(1)?.for_each(|value| *to = value),
            _ => {
                moving.push(track as u32);
                let mut range = ranges.take(2)?;
                limits.push(std::array::from_fn(|_| range.next().unwrap_or_default()));
            }
        }
    }
    if formats < moving.len() {
        return Err(Error::Inconsistent("a segment has fewer formats than there are moving tracks"));
    }
    let samples_at = |data: usize| data.saturating_add(formats).next_multiple_of(4);
    let layout = Layout { segments, firsts: SIZE, headers, database: database_row, samples_at };
    let timeline = Timeline::read(header, source.0, &layout, database)?;
    Ok(Parts { still, moving, ranges: by_eights(&limits), formats: Formats::BySegment, timeline })
}

fn by_eights(limits: &[[f32; 2]]) -> Vec<Range<1>> {
    let eight = |limits: &[[f32; 2]]| {
        let mut range = Range::default();
        for (n, [min, extent]) in limits.iter().enumerate() {
            range.min[0].0[n] = *min;
            range.extent[0].0[n] = *extent;
        }
        range
    };
    limits.chunks(WIDTH).map(eight).collect()
}

/// Floats taken from the front.
struct Values<'a>(&'a [u8]);

impl<'a> Values<'a> {
    fn take(&mut self, count: usize) -> Result<impl Iterator<Item = f32> + 'a, Error> {
        let (taken, rest) = self.0.split_at_checked(count * 4).ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(floats(taken))
    }
}

/// Decodes the values of one clip.
#[derive(Debug)]
pub struct Player<'c, 'a> {
    clip: &'c Floats<'a>,
    /// How the floats are packed in the segment decoded last.
    packs: Vec<Pack<1>>,
    segment: Option<u32>,
    recent: Recent<Eight>,
}

impl Player<'_, '_> {
    /// The values at a time in seconds, blended from the samples around it. A time outside the clip gives the nearest
    /// one inside.
    ///
    /// # Panics
    ///
    /// If `out` does not hold as many floats as [`Floats::values`] says.
    pub fn pose(&mut self, time: f32, out: &mut [f32]) {
        self.place(|timeline| timeline.at(time), out);
    }

    /// The values of one sample. One past the last gives the last.
    ///
    /// # Panics
    ///
    /// If `out` does not hold as many floats as [`Floats::values`] says.
    pub fn sample(&mut self, sample: usize, out: &mut [f32]) {
        self.place(|timeline| timeline.sample(sample), out);
    }

    fn place(&mut self, when: impl Fn(&Timeline) -> Span, out: &mut [f32]) {
        let Self { clip, packs, segment, recent } = self;
        out.copy_from_slice(&clip.still);
        let Some(timeline) = &clip.timeline else { return };
        let span = when(timeline);
        let [first, second] = recent.load(&span, |key: Key, values| {
            if *segment != Some(key.segment) {
                clip.packs(timeline, key.segment as usize, packs);
                *segment = Some(key.segment);
            }
            let (stream, from) = timeline.stream(key);
            for ((pack, range), value) in packs.iter().zip(&clip.ranges).zip(values) {
                *value = pack.unpack::<Baseline>(range, stream, from)[0].0;
                pack.place_raw(stream, from, std::slice::from_mut(value));
            }
        });
        let alpha = Lanes::<Baseline>::splat(span.alpha);
        for (places, (first, second)) in clip.moving.chunks(WIDTH).zip(first.iter().zip(second)) {
            let values = if span.alpha == 0.0 { (Lanes::<Baseline>::of(*first) + Lanes::splat(0.0)).0 } else { Lanes::of(*first).lerp(Lanes::of(*second), alpha).0 };
            for (place, value) in places.iter().zip(values.0) {
                out[*place as usize] = value;
            }
        }
    }
}
