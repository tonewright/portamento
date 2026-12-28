// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which samples a time falls between, and where their bits are.

use crate::bytes::Bytes;
use crate::database::{Database, Tier};
use crate::{Error, Header};

/// A run of samples that share their formats and ranges.
#[derive(Debug)]
pub(crate) struct Segment {
    /// Its first sample.
    first: u32,
    /// The size of one sample of every track.
    pose_bits: u32,
    /// Where the translations' and the scales' bits begin in a sample.
    pub starts: [u32; 2],
    /// Where its formats and ranges are, which its samples follow.
    pub data: usize,
    /// Its samples.
    stream: usize,
    /// Where samples are left out: a bit for each sample it holds itself, the first in the highest.
    kept: u32,
    tiers: [Tier; 2],
}

/// One sample of every track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    pub segment: u32,
    index: u32,
}

/// The two samples around a time, and how far it is from the first to the second.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    pub keys: [Key; 2],
    pub alpha: f32,
}

#[derive(Debug)]
pub(crate) struct Timeline<'a> {
    /// The tracks' buffer from the header of their own kind on, which offsets count from.
    pub bytes: &'a [u8],
    bulk: [&'a [u8]; 2],
    samples: u32,
    rate: f32,
    duration: f32,
    wraps: bool,
    stripped: bool,
    pub segments: Vec<Segment>,
}

/// Where a kind of tracks puts its segments.
pub(crate) struct Layout<F> {
    pub segments: usize,
    /// The table of first samples, which only several segments have.
    pub firsts: usize,
    pub headers: usize,
    /// The database's row for these tracks.
    pub database: usize,
    /// Where the samples of a segment begin, by where the segment does.
    pub samples_at: F,
}

/// The most samples a segment can have where a bit stands for each.
const MOST_KEPT: u32 = u32::BITS;

impl<'a> Timeline<'a> {
    pub fn read(
        header: &Header,
        bytes: &'a [u8],
        layout: &Layout<impl Fn(usize) -> usize>,
        database: Option<&Database<'a>>,
    ) -> Result<Self, Error> {
        let source = Bytes(bytes);
        let samples = header.samples as u32;
        let has_database = header.has_database();
        let stripped = has_database || header.flags.is_stripped();
        let database = match (has_database, database) {
            (true, None) => return Err(Error::NeedsDatabase),
            (true, Some(database)) => {
                let clip = source.u32(layout.database)?;
                if !database.holds(clip, header.hash) {
                    return Err(Error::OtherDatabase);
                }
                Some((database, clip))
            }
            (false, _) => None,
        };
        let size = if stripped { 20 } else { 16 };
        let headers = source.slice(layout.headers, layout.segments.checked_mul(size).ok_or(Error::Truncated)?)?;
        let firsts = if layout.segments > 1 { source.slice(layout.firsts, layout.segments * 4)? } else { &[0; 4] };

        let mut segments: Vec<Segment> = Vec::with_capacity(layout.segments);
        for (n, (row, first)) in headers.chunks_exact(size).zip(firsts.chunks_exact(4)).enumerate() {
            let [pose_bits, rotation_bits, translation_bits, data] = Bytes(row).u32s(0)?;
            let first = Bytes(first).u32(0)?;
            let data = data as usize;
            if data > bytes.len() {
                return Err(Error::Truncated);
            }
            segments.push(Segment {
                first,
                pose_bits,
                starts: [rotation_bits, rotation_bits.saturating_add(translation_bits)],
                data,
                stream: (layout.samples_at)(data),
                kept: if stripped { Bytes(row).u32(16)? } else { 0 },
                tiers: database.map_or_else(Default::default, |(database, clip)| database.tiers(clip, n as u32)),
            });
        }
        let bulk = database.map_or([&[] as &[u8]; 2], |(database, _)| database.bulk);
        let timeline = Self {
            bytes,
            bulk,
            samples,
            rate: header.rate,
            duration: header.duration(),
            wraps: header.wraps(),
            stripped,
            segments,
        };
        timeline.check()?;
        Ok(timeline)
    }

    /// One segment without a header, as the simplest tracks have.
    pub fn plain(header: &Header, bytes: &'a [u8], stream: usize, pose_bits: u32) -> Result<Self, Error> {
        let segment = Segment { first: 0, pose_bits, starts: [0; 2], data: 0, stream, kept: 0, tiers: Default::default() };
        let timeline = Self {
            bytes,
            bulk: [&[]; 2],
            samples: header.samples as u32,
            rate: header.rate,
            duration: header.duration(),
            wraps: header.wraps(),
            stripped: false,
            segments: vec![segment],
        };
        timeline.check()?;
        Ok(timeline)
    }

    /// That the segments cover the samples in order, and that every sample is inside its buffer.
    fn check(&self) -> Result<(), Error> {
        if self.segments.first().is_none_or(|segment| segment.first != 0) {
            return Err(Error::Inconsistent("no segment begins at the first sample"));
        }
        let fits = |bytes: &[u8], at: usize, samples: u32, pose_bits: u32| {
            let bits = u64::from(samples) * u64::from(pose_bits);
            bytes.get(at..).is_some_and(|rest| bits.div_ceil(8) <= rest.len() as u64)
        };
        for (n, segment) in self.segments.iter().enumerate() {
            let end = self.segments.get(n + 1).map_or(self.samples, |next| next.first);
            let samples = end.checked_sub(segment.first).filter(|n| *n > 0);
            let samples = samples.ok_or(Error::Inconsistent("the segments are not in the samples' order"))?;
            if self.stripped && samples > MOST_KEPT {
                return Err(Error::Inconsistent("a segment has more samples than it can name"));
            }
            if segment.starts[1] > segment.pose_bits {
                return Err(Error::Inconsistent("a sample is shorter than its parts"));
            }
            let own = if self.stripped { segment.kept.count_ones() } else { samples };
            let tiers = segment.tiers.iter().zip(self.bulk);
            if !fits(self.bytes, segment.stream, own, segment.pose_bits)
                || !tiers.into_iter().all(|(tier, bulk)| fits(bulk, tier.at as usize, tier.kept.count_ones(), segment.pose_bits))
            {
                return Err(Error::Truncated);
            }
        }
        Ok(())
    }

    /// The samples around a time in seconds, held to the tracks' own duration.
    pub fn at(&self, time: f32) -> Span {
        // A time that is not a number becomes the first sample's.
        let time = time.max(0.0).min(self.duration);
        let mut place = time * self.rate;
        let last = self.samples - 1;
        let mut first = place as u32;
        if first > last {
            (place, first) = if self.wraps { (0.0, 0) } else { (last as f32, last) };
        }
        self.span(place, first)
    }

    /// One sample, which is blended from its neighbours if it was left out.
    pub fn sample(&self, sample: usize) -> Span {
        let sample = sample.min(self.samples as usize - 1) as u32;
        self.span(sample as f32, sample)
    }

    fn span(&self, place: f32, first: u32) -> Span {
        let next = if first + 1 < self.samples {
            first + 1
        } else if self.wraps {
            0
        } else {
            first
        };
        let from = self.segment_of(first);
        let to = match self.segments.get(from + 1) {
            _ if next == 0 => 0,
            Some(after) if next >= after.first => from + 1,
            _ => from,
        };
        let key = |segment: usize, sample: u32| Key { segment: segment as u32, index: sample - self.segments[segment].first };
        let keys = [key(from, first), key(to, next)];
        if !self.stripped {
            return Span { keys, alpha: place - first as f32 };
        }

        let have = |key: Key| {
            let segment = &self.segments[key.segment as usize];
            segment.tiers.iter().fold(segment.kept, |all, tier| all | tier.kept)
        };
        // The nearest samples there are, one at or before the first and one at or after the second.
        let (before, after) = (have(keys[0]) & (u32::MAX << (31 - keys[0].index)), have(keys[1]) & (u32::MAX >> keys[1].index));
        let keys = [
            Key { index: 31 - before.trailing_zeros().min(31), ..keys[0] },
            Key { index: after.leading_zeros().min(31), ..keys[1] },
        ];
        let [first, second] = keys.map(|key| self.segments[key.segment as usize].first + key.index);
        let alpha = match second.checked_sub(first) {
            Some(0) => 0.0,
            Some(apart) => (place - first as f32) / apart as f32,
            None => place - first as f32,
        };
        Span { keys, alpha }
    }

    fn segment_of(&self, sample: u32) -> usize {
        // Segments are about equally long, so the guess is off by one at most in tracks the original wrote.
        let guess = (u64::from(sample) * self.segments.len() as u64 / u64::from(self.samples)) as usize;
        let mut segment = guess.min(self.segments.len() - 1);
        while self.segments[segment].first > sample {
            segment -= 1;
        }
        while self.segments.get(segment + 1).is_some_and(|next| next.first <= sample) {
            segment += 1;
        }
        segment
    }

    /// The buffer a sample is in, and its first bit there.
    pub fn stream(&self, key: Key) -> (&'a [u8], usize) {
        let segment = &self.segments[key.segment as usize];
        let (bytes, at, nth) = if self.stripped {
            let mask = (1 << 31) >> key.index;
            let tier = segment.tiers.iter().position(|tier| tier.kept & mask != 0);
            let (bytes, at, kept) = match tier {
                Some(n) => (self.bulk[n], segment.tiers[n].at as usize, segment.tiers[n].kept),
                None => (self.bytes, segment.stream, segment.kept),
            };
            (bytes, at, (kept & !(u32::MAX >> key.index)).count_ones())
        } else {
            (self.bytes, segment.stream, key.index)
        };
        (&bytes[at..], nth as usize * segment.pose_bits as usize)
    }
}

/// The last two samples decoded. Playing forwards or backwards decodes each sample once, however many poses fall
/// between two of them.
#[derive(Debug)]
pub(crate) struct Recent<T> {
    slots: [(Option<Key>, Vec<T>); 2],
}

impl<T: Copy + Default> Recent<T> {
    pub fn new(len: usize) -> Self {
        Self { slots: std::array::from_fn(|_| (None, vec![T::default(); len])) }
    }

    /// Both samples of a span, decoding what is not at hand. The second is not looked at where `alpha` is 0.
    pub fn load(&mut self, span: &Span, mut decode: impl FnMut(Key, &mut [T])) -> [&[T]; 2] {
        let [first, second] = span.keys;
        if self.slots[0].0 != Some(first) && (self.slots[1].0 == Some(first) || self.slots[0].0 == Some(second)) {
            self.slots.swap(0, 1);
        }
        let wanted = if span.alpha == 0.0 { 1 } else { 2 };
        for ((held, values), key) in self.slots.iter_mut().zip([first, second]).take(wanted) {
            if *held != Some(key) {
                decode(key, values);
                *held = Some(key);
            }
        }
        [&self.slots[0].1, &self.slots[1].1]
    }
}
