//! Four tracks of one or three packed components each, unpacked together.

use crate::bits;
use crate::bytes::floats;
use crate::lanes::{Lanes, Unpack};

/// Four vectors, each component in a lane of its own.
pub(crate) type Four = [Lanes; 4];

/// The ranges four tracks' components were reduced to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Range<const C: usize> {
    pub min: [Lanes; C],
    pub extent: [Lanes; C],
}

/// How four tracks are packed in one segment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pack<const C: usize> {
    /// The first bit of each in a sample.
    pub at: [u32; 4],
    /// The bits of each one's components.
    pub bits: [u8; 4],
    /// A bit for each whose components are whole floats, outside all ranges.
    pub raw: u8,
    /// The largest number each one's bits can hold, inverted.
    pub scale: Lanes,
    pub range: Range<C>,
}

impl<const C: usize> Default for Range<C> {
    fn default() -> Self {
        Self { min: [Lanes::splat(0.0); C], extent: [Lanes::splat(1.0); C] }
    }
}

impl<const C: usize> Default for Pack<C> {
    fn default() -> Self {
        Self { at: [0; 4], bits: [0; 4], raw: 0, scale: Lanes::default(), range: Range::default() }
    }
}

impl Range<3> {
    /// Up to four tracks of `x`, `y` and `z` least values, then extents, one component of all tracks at a time.
    pub fn of_components(bytes: &[u8]) -> Self {
        let mut range = Self::default();
        for (row, lanes) in bytes.chunks_exact(bytes.len() / 6).zip(range.min.iter_mut().chain(&mut range.extent)) {
            *lanes = row_of(row);
        }
        range
    }

    /// The same, one track at a time.
    pub fn of_tracks(bytes: &[u8]) -> Self {
        let mut range = Self::default();
        for (n, track) in bytes.chunks_exact(24).enumerate() {
            let mut values = floats(track);
            for (lanes, value) in range.min.iter_mut().chain(&mut range.extent).zip(&mut values) {
                lanes.0[n] = value;
            }
        }
        range
    }
}

/// Up to four floats.
#[inline(always)]
pub(crate) fn row_of(bytes: &[u8]) -> Lanes {
    if let Some(all) = bytes.first_chunk() {
        return Lanes::from_file(all);
    }
    let mut lanes = Lanes::default();
    lanes.0.iter_mut().zip(floats(bytes)).for_each(|(lane, value)| *lane = value);
    lanes
}

impl<const C: usize> Range<C> {
    #[inline(always)]
    fn restore(&self, values: [Lanes; C]) -> [Lanes; C] {
        std::array::from_fn(|n| values[n] * self.extent[n] + self.min[n])
    }
}

/// `1 / (2^bits - 1)`, and nothing where there are no bits.
static SCALES: [f32; 32] = {
    let mut scales = [0.0; 32];
    let mut n = 1;
    while n <= bits::MOST {
        scales[n as usize] = 1.0 / ((1u32 << n) - 1) as f32;
        n += 1;
    }
    scales
};

impl<const C: usize> Pack<C> {
    /// Say how four tracks are packed: one after another from bit `at` on, each in so many `bits` a component, which
    /// `raw_mark` says are floats. The answer is the size of a sample of them.
    #[inline(always)]
    pub fn set(&mut self, at: u32, bits: [u8; 4], raw_mark: u8) -> u32 {
        let mut size = 0;
        self.raw = 0;
        for (n, bits) in bits.into_iter().enumerate() {
            let raw = bits == raw_mark;
            let packed = if raw { 0 } else { bits };
            self.at[n] = at + size;
            self.bits[n] = packed;
            self.raw |= u8::from(raw) << n;
            self.scale.0[n] = SCALES[usize::from(packed) % SCALES.len()];
            size += C as u32 * if raw { bits::WHOLE } else { u32::from(bits) };
        }
        size
    }

    /// The first bit of each track in a sample whose bits begin at `from`.
    #[inline(always)]
    fn first(&self, from: usize) -> [usize; 4] {
        std::array::from_fn(|n| from + self.at[n] as usize)
    }

    #[inline(always)]
    fn restore(&self, ints: [Lanes; C], clip: &Range<C>, stream: &[u8], from: usize) -> [Lanes; C] {
        let mut values = clip.restore(self.range.restore(ints.map(|ints| ints * self.scale)));
        if self.raw != 0 {
            self.place_raw(stream, from, &mut values);
        }
        values
    }

    #[cold]
    fn place_raw(&self, stream: &[u8], from: usize, values: &mut [Lanes; C]) {
        for n in (0..4).filter(|n| self.raw >> n & 1 != 0) {
            let raw = bits::raw::<C>(stream, from + self.at[n] as usize);
            for (lanes, value) in values.iter_mut().zip(raw) {
                lanes.0[n] = value;
            }
        }
    }
}

impl Pack<3> {
    /// One sample of the four, whose bits begin at `from`.
    #[inline(always)]
    pub fn unpack<U: Unpack>(&self, clip: &Range<3>, stream: &[u8], from: usize) -> [Lanes; 3] {
        self.restore(U::three(stream, self.first(from), self.bits), clip, stream, from)
    }
}

impl Pack<1> {
    /// One sample of the four, whose bits begin at `from`.
    #[inline(always)]
    pub fn unpack(&self, clip: &Range<1>, stream: &[u8], from: usize) -> [Lanes; 1] {
        let first = self.first(from);
        let ints = std::array::from_fn(|n| bits::packed::<1>(stream, first[n], u32::from(self.bits[n]))[0]);
        self.restore([Lanes::from_ints(ints)], clip, stream, from)
    }
}

/// The missing component of unit rotations stored by the other three, which were chosen to leave it positive.
#[inline(always)]
pub(crate) fn with_w([x, y, z]: [Lanes; 3]) -> Four {
    let squared = Lanes::splat(1.0) - x * x - y * y - z * z;
    // Rounding can take it below zero.
    [x, y, z, squared.abs().sqrt()]
}

#[inline(always)]
pub(crate) fn dot(a: &Four, b: &Four) -> Lanes {
    a[3] * b[3] + (a[2] * b[2] + (a[1] * b[1] + a[0] * b[0]))
}

#[inline(always)]
pub(crate) fn normalized(four: Four) -> Four {
    let inverse = Lanes::splat(1.0) / dot(&four, &four).sqrt();
    four.map(|component| component * inverse)
}
