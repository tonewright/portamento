//! Eight tracks of one or three packed components each, unpacked together.
//!
//! The loops here are written out: at this width `array::map` is called rather than inlined.

use crate::bits;
use crate::bytes::floats;
use crate::lanes::{Eight, Lanes, Processor, WIDTH};

/// The `x`, `y`, `z` and `w` of eight vectors.
pub(crate) type Vectors = [Eight; 4];

/// The ranges eight tracks' components were reduced to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Range<const C: usize> {
    pub min: [Eight; C],
    pub extent: [Eight; C],
}

/// How eight tracks are packed in one segment.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pack<const C: usize> {
    /// The first bit of each in a sample.
    pub at: [u32; WIDTH],
    /// The bits of each one's components.
    pub bits: [u8; WIDTH],
    /// A bit for each whose components are whole floats, outside all ranges.
    pub raw: u8,
    /// One over the largest number each one's bits can hold.
    pub scale: Eight,
    pub range: Range<C>,
}

impl<const C: usize> Default for Range<C> {
    fn default() -> Self {
        Self { min: [Eight::default(); C], extent: [Eight([1.0; WIDTH]); C] }
    }
}

impl Range<3> {
    /// Up to eight tracks of `x`, `y` and `z` least values, then extents. They are stored one component of up to four
    /// tracks at a time, or one track at a time.
    pub fn read(bytes: &[u8], by_component: bool) -> Self {
        let mut range = Self::default();
        let mut parts = range.min.iter_mut().chain(&mut range.extent);
        if by_component {
            let mut fours = bytes.chunks(4 * 24);
            let (low, high) = (fours.next().unwrap_or_default(), fours.next().unwrap_or_default());
            for (n, eight) in parts.enumerate() {
                for (half, four) in eight.0.chunks_exact_mut(4).zip([low, high]) {
                    let row = four.len() / 6;
                    half.iter_mut().zip(floats(&four[n * row..][..row])).for_each(|(lane, value)| *lane = value);
                }
            }
        } else {
            let parts: [&mut Eight; 6] = std::array::from_fn(|_| parts.next().expect("three least values and three extents"));
            for (n, track) in bytes.chunks_exact(24).enumerate() {
                for (c, value) in floats(track).enumerate() {
                    parts[c].0[n] = value;
                }
            }
        }
        range
    }
}

impl<const C: usize> Pack<C> {
    /// Say how eight tracks are packed: one after another from bit `at` on, each in so many `bits` a component, which
    /// `raw_mark` says are floats. The answer is the first bit after them.
    #[inline(always)]
    pub fn set<P: Processor>(&mut self, at: u32, bits: [u8; WIDTH], raw_mark: u8) -> u32 {
        let places = P::places(at, C as u32, bits, raw_mark);
        let most = Lanes::<P>::of(places.powers) - Lanes::splat(1.0);
        let scale = (Lanes::splat(1.0) / most).or_where(most.is_zero(), Lanes::splat(0.0));
        (self.at, self.bits, self.raw, self.scale) = (places.at, bits, places.raw, scale.0);
        places.end
    }

    /// The first bit of each track in a sample whose bits begin at `from`.
    #[inline(always)]
    fn first(&self, from: usize) -> [usize; WIDTH] {
        let mut first = [from; WIDTH];
        for (first, at) in first.iter_mut().zip(self.at) {
            *first += at as usize;
        }
        first
    }

    /// The values from the numbers in the stream, which are parts of a segment's range, which is part of the clip's.
    #[inline(always)]
    fn restore<P: Processor>(&self, numbers: [Eight; C], clip: &Range<C>) -> [Lanes<P>; C] {
        let mut values = [Lanes::splat(0.0); C];
        for c in 0..C {
            let part = Lanes::of(numbers[c]) * Lanes::of(self.scale);
            let part = part * Lanes::of(self.range.extent[c]) + Lanes::of(self.range.min[c]);
            values[c] = part * Lanes::of(clip.extent[c]) + Lanes::of(clip.min[c]);
        }
        values
    }

    /// Put in the tracks whose components are whole floats, which unpacking leaves out so that it need not ask.
    pub fn place_raw(&self, stream: &[u8], from: usize, values: &mut [Eight]) {
        for n in (0..WIDTH).filter(|n| self.raw >> n & 1 != 0) {
            let raw = bits::raw::<C>(stream, from + self.at[n] as usize);
            for (lanes, value) in values.iter_mut().zip(raw) {
                lanes.0[n] = value;
            }
        }
    }
}

impl Pack<3> {
    /// One sample of the eight, whose bits begin at `from`.
    #[inline(always)]
    pub fn unpack<P: Processor>(&self, clip: &Range<3>, stream: &[u8], from: usize) -> [Lanes<P>; 3] {
        self.restore(P::three(stream, self.first(from), self.bits), clip)
    }
}

impl Pack<1> {
    /// One sample of the eight, whose bits begin at `from`.
    #[inline(always)]
    pub fn unpack<P: Processor>(&self, clip: &Range<1>, stream: &[u8], from: usize) -> [Lanes<P>; 1] {
        self.restore([P::one(stream, self.first(from), self.bits)], clip)
    }
}

/// The missing component of unit rotations stored by the other three, which were chosen to leave it positive.
#[inline(always)]
pub(crate) fn with_w<P: Processor>([x, y, z]: [Lanes<P>; 3]) -> Vectors {
    let squared = Lanes::splat(1.0) - x * x - y * y - z * z;
    // Rounding can take it below zero.
    [x.0, y.0, z.0, squared.abs().sqrt().0]
}

#[inline(always)]
pub(crate) fn dot<P: Processor>(a: [Lanes<P>; 4], b: [Lanes<P>; 4]) -> Lanes<P> {
    a[3] * b[3] + (a[2] * b[2] + (a[1] * b[1] + a[0] * b[0]))
}

#[inline(always)]
pub(crate) fn normalized<P: Processor>(vectors: [Lanes<P>; 4]) -> [Lanes<P>; 4] {
    let inverse = Lanes::splat(1.0) / dot(vectors, vectors).sqrt();
    let [x, y, z, w] = vectors;
    [x * inverse, y * inverse, z * inverse, w * inverse]
}

/// Vectors in a processor's hands, and back in memory.
#[inline(always)]
pub(crate) fn held<P: Processor>([x, y, z, w]: Vectors) -> [Lanes<P>; 4] {
    [Lanes::of(x), Lanes::of(y), Lanes::of(z), Lanes::of(w)]
}

#[inline(always)]
pub(crate) fn stored<P: Processor>([x, y, z, w]: [Lanes<P>; 4]) -> Vectors {
    [x.0, y.0, z.0, w.0]
}
