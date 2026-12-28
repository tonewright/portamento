//! Four tracks of one or three packed components each, unpacked together.

use crate::bits;
use crate::bytes::floats;
use crate::lanes::Lanes;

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
        let tracks = bytes.len() / 24;
        for (n, value) in floats(bytes).enumerate() {
            let part = if n < tracks * 3 { &mut range.min } else { &mut range.extent };
            part[n / tracks % 3].0[n % tracks] = value;
        }
        range
    }

    /// The same, one track at a time.
    pub fn of_tracks(bytes: &[u8]) -> Self {
        let mut range = Self::default();
        for (n, value) in floats(bytes).enumerate() {
            let part = if n % 6 < 3 { &mut range.min } else { &mut range.extent };
            part[n % 3].0[n / 6] = value;
        }
        range
    }
}

impl<const C: usize> Range<C> {
    #[inline(always)]
    fn restore(&self, values: [Lanes; C]) -> [Lanes; C] {
        std::array::from_fn(|n| values[n] * self.extent[n] + self.min[n])
    }
}

/// `1 / (2^bits - 1)`, and nothing where there are no bits.
pub(crate) const SCALES: [f32; bits::MOST as usize + 1] = {
    let mut scales = [0.0; bits::MOST as usize + 1];
    let mut n = 1;
    while n < scales.len() {
        scales[n] = 1.0 / ((1u32 << n) - 1) as f32;
        n += 1;
    }
    scales
};

impl<const C: usize> Pack<C> {
    /// Say how one track is packed: from bit `at` on, in `bits` a component, which `raw_mark` says are floats. The answer
    /// is the size of a sample of it.
    pub fn set(&mut self, track: usize, at: u32, bits: u8, raw_mark: u8) -> u32 {
        self.at[track] = at;
        if bits == raw_mark {
            self.raw |= 1 << track;
            return C as u32 * bits::WHOLE;
        }
        self.bits[track] = bits;
        self.scale.0[track] = SCALES[usize::from(bits)];
        C as u32 * u32::from(bits)
    }

    /// One sample of the four, whose bits begin at `from`.
    #[inline(always)]
    pub fn unpack(&self, clip: &Range<C>, stream: &[u8], from: usize) -> [Lanes; C] {
        let packed: [[i32; C]; 4] = std::array::from_fn(|n| bits::packed(stream, from + self.at[n] as usize, u32::from(self.bits[n])));
        let values =
            std::array::from_fn(|c| Lanes::from_ints([packed[0][c], packed[1][c], packed[2][c], packed[3][c]]) * self.scale);
        let mut values = clip.restore(self.range.restore(values));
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
