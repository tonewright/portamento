// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tracks of one to four floats: curves, colours, whatever a game animates beside its bones.

use crate::bits;
use crate::bytes::{words, Bytes, WORD};
use crate::kept::Kept;
use crate::lanes::{best, Baseline, Eight, Lanes, Processor, Work, WIDTH};
use crate::packed::{Pack, Range};
use crate::timeline::{Key, Layout, Span, Timeline};
use crate::{Database, Error, Header, Kind};

/// A clip of float tracks, read and checked, whose samples are still packed.
#[derive(Clone, Debug)]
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

/// How many tracks a word says the kind of in HoYoverse's layout, in two bits each, the first in the highest.
const KINDS: usize = 16;

/// Where the number of bits of each moving float is.
#[derive(Clone, Debug)]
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
        let Kind::Floats(width) = header.kind else { return Err(Error::OtherKind(header.kind)) };
        let source = Bytes(Bytes(bytes).slice(0, header.size)?).from(Header::END)?;
        let width = usize::from(width);
        if header.tracks == 0 || header.samples == 0 {
            // What says how each is packed is there all the same, which bounds what a false number of tracks can take.
            source.slice(0, header.tracks.div_ceil(KINDS) * WORD)?;
            let (still, formats) = (vec![0.0; header.tracks * width], Formats::Fixed(Vec::new()));
            return Ok(Self { header, width, still, moving: Vec::new(), ranges: Vec::new(), formats, timeline: None });
        }
        let parts = if header.has_database() { split(&header, source, database)? } else { whole(&header, source, width)? };
        let Parts { still, moving, ranges, formats, timeline } = parts;
        Ok(Self { header, width, still, moving, ranges, formats, timeline: Some(timeline) })
    }

    /// What the buffer says of itself.
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// How many tracks a pose has.
    pub fn tracks(&self) -> usize {
        self.header.tracks
    }

    /// The floats of each track, one to four.
    pub fn width(&self) -> usize {
        self.width
    }

    /// How many floats a pose has in all: those of the first track, then those of the next.
    pub fn pose_len(&self) -> usize {
        self.still.len()
    }

    /// How the moving floats are packed in one segment.
    fn packs(&self, timeline: &Timeline, segment: u32, out: &mut [Pack<1>]) {
        let (named, rates) = match &self.formats {
            Formats::Fixed(bits) => (bits.as_slice(), None),
            Formats::BySegment => {
                let (bytes, at) = timeline.data(segment);
                (&bytes[at..], Some(self.header.version.rates()))
            }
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
    let (mut constants, mut ranges) = (source.from(constants as usize)?, source.from(ranges as usize)?);
    let mut sample_bits = 0u64;
    for (track, named) in named.iter().enumerate() {
        let bits = rates.get(usize::from(*named)).copied();
        let bits = bits.ok_or(Error::Inconsistent("a track is packed with an impossible number of bits"))?;
        let of_track = track * width..(track + 1) * width;
        sample_bits += u64::from(bits) * width as u64;
        if bits == 0 {
            still[of_track].iter_mut().zip(take(&mut constants, width)?).for_each(|(to, value)| *to = value);
            continue;
        }
        moving.extend(of_track.map(|n| n as u32));
        fixed.resize(moving.len(), bits);
        if u32::from(bits) == bits::WHOLE {
            limits.resize(moving.len(), [0.0, 1.0]);
        } else {
            let (least, extents) = (take(&mut ranges, width)?, take(&mut ranges, width)?);
            limits.extend(least.zip(extents).map(|(min, extent)| [min, extent]));
        }
    }
    if sample_bits != u64::from(pose_bits) {
        return Err(Error::Inconsistent("a sample is not as long as its tracks"));
    }
    let timeline = Timeline::plain(header, source.0, samples as usize, pose_bits)?;
    Ok(Parts { still, moving, ranges: by_eights(&limits), formats: Formats::Fixed(fixed), timeline })
}

/// HoYoverse's layout for tracks with a database: segments as transform tracks have, and two bits a track to say whether
/// it moves.
fn split<'a>(header: &Header, source: Bytes<'a>, database: Option<&Database<'a>>) -> Result<Parts<'a>, Error> {
    const SIZE: usize = 7 * WORD;
    if header.kind != Kind::Floats(1) {
        return Err(Error::Inconsistent("only tracks of one float can have a database"));
    }
    let [formats, segments, headers, kinds, database_row, constants, ranges] = source.u32s(0)?.map(|n| n as usize);
    let kinds = words(source.slice(kinds, header.tracks.div_ceil(KINDS) * WORD)?);
    let kinds = kinds.flat_map(|word| (1..=KINDS).map(move |n| word >> (u32::BITS as usize - 2 * n) & 0b11));
    let mut still = vec![0.0; header.tracks];
    let (mut moving, mut limits) = (Vec::with_capacity(header.tracks), Vec::with_capacity(header.tracks));
    let (mut constants, mut ranges) = (source.from(constants)?, source.from(ranges)?);
    for (track, (to, kind)) in still.iter_mut().zip(kinds).enumerate() {
        match kind {
            0 => {}
            1 => take(&mut constants, 1)?.for_each(|value| *to = value),
            _ => {
                moving.push(track as u32);
                let mut range = take(&mut ranges, 2)?;
                limits.push(std::array::from_fn(|_| range.next().unwrap_or_default()));
            }
        }
    }
    if formats < moving.len() {
        return Err(Error::Inconsistent("a segment has fewer formats than there are moving tracks"));
    }
    let samples_at = |data: usize| (data + formats).next_multiple_of(WORD);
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

/// Take floats from the front.
fn take<'a>(bytes: &mut Bytes<'a>, count: usize) -> Result<impl Iterator<Item = f32> + 'a, Error> {
    Ok(words(bytes.take(count * WORD)?).map(f32::from_bits))
}

/// Decodes poses of [`Floats`], as [`TransformPlayer`](crate::TransformPlayer) does those of transforms.
#[derive(Clone, Debug, Default)]
pub struct FloatPlayer(Kept<1, Eight>);

impl FloatPlayer {
    /// A player that has decoded nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The values of `clip` at a time in seconds, blended from the samples around it. A time outside the clip gives the
    /// nearest one inside.
    ///
    /// # Panics
    ///
    /// If `out` does not hold as many floats as [`Floats::pose_len`] says.
    #[track_caller]
    pub fn pose(&mut self, clip: &Floats, time: f32, out: &mut [f32]) {
        self.place(clip, |timeline| timeline.at(time), out);
    }

    /// The values of `clip` at one of its samples. A sample that was left out of the clip is blended from its neighbours, and
    /// a number past the last sample gives the last.
    ///
    /// # Panics
    ///
    /// If `out` does not hold as many floats as [`Floats::pose_len`] says.
    #[track_caller]
    pub fn sample(&mut self, clip: &Floats, sample: usize, out: &mut [f32]) {
        self.place(clip, |timeline| timeline.sample(sample), out);
    }

    #[track_caller]
    fn place(&mut self, clip: &Floats, when: impl Fn(&Timeline) -> Span, out: &mut [f32]) {
        assert!(out.len() == clip.pose_len(), "a slice of {} floats for a clip of {}", out.len(), clip.pose_len());
        out.copy_from_slice(&clip.still);
        let Some(timeline) = &clip.timeline else { return };
        let span = when(timeline);
        let prepare = |segment, packs: &mut [_]| clip.packs(timeline, segment, packs);
        let decode = |packs: &[_], key: Key, out: &mut [_]| {
            let (stream, from) = timeline.stream(key);
            best(Decode { ranges: &clip.ranges, packs, stream, from, out });
        };
        let [first, second] = self.0.load(timeline, clip.ranges.len(), &span, prepare, decode);
        best(Blend { moving: &clip.moving, first, second, alpha: span.alpha, out });
    }
}

/// Decode every moving float of one sample.
struct Decode<'a> {
    ranges: &'a [Range<1>],
    packs: &'a [Pack<1>],
    stream: &'a [u8],
    from: usize,
    out: &'a mut [Eight],
}

impl Work for Decode<'_> {
    #[inline(always)]
    fn run<P: Processor>(self) {
        let Self { ranges, packs, stream, from, out } = self;
        for ((pack, range), value) in packs.iter().zip(ranges).zip(out) {
            *value = pack.unpack::<P>(range, stream, from)[0].0;
            pack.place_raw(stream, from, std::slice::from_mut(value));
        }
    }
}

/// Place every moving float between two samples.
struct Blend<'a> {
    moving: &'a [u32],
    first: &'a [Eight],
    second: &'a [Eight],
    alpha: f32,
    out: &'a mut [f32],
}

impl Work for Blend<'_> {
    #[inline(always)]
    fn run<P: Processor>(self) {
        let Self { moving, first, second, alpha, out } = self;
        let still = alpha == 0.0;
        let alpha = Lanes::<P>::splat(alpha);
        for (places, (first, second)) in moving.chunks(WIDTH).zip(first.iter().zip(second)) {
            let first = Lanes::of(*first);
            let values = if still { first.unblended() } else { first.lerp(Lanes::of(*second), alpha) };
            for (place, value) in places.iter().zip(values.0 .0) {
                out[*place as usize] = value;
            }
        }
    }
}
