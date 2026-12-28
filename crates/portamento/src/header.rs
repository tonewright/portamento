// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::bytes::Bytes;
use crate::Error;

/// What a buffer of compressed tracks says of itself.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Header {
    /// The size of the whole buffer in bytes. Two buffers stored in a row are told apart by it.
    pub size: usize,
    /// The hash of everything after it.
    pub hash: u32,
    /// The version of the format.
    pub version: Version,
    /// What each track is made of.
    pub kind: Kind,
    /// How many tracks there are.
    pub tracks: usize,
    /// How many samples each track has.
    pub samples: usize,
    /// Samples a second.
    pub rate: f32,
    pub(crate) flags: Flags,
}

/// A version of the format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub(crate) u16);

/// What a track is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A rotation, a translation and a scale.
    Transform,
    /// This many floats, one to four.
    Floats(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Flags(pub u32);

impl Version {
    const V2_0: Self = Self(7);
    /// The first whose whole floats are marked by 31 bits.
    const MARK_31: Self = Self(9);
    /// The last whose layout is known here.
    const V2_1: Self = Self(10);
    /// HoYoverse's own, whose floats can be split into a database.
    pub(crate) const HOYO: Self = Self(100);

    /// The number that marks a transform's component as a whole float.
    pub(crate) fn raw_mark(self) -> u8 {
        if self >= Self::MARK_31 && self != Self::HOYO { 31 } else { 32 }
    }

    /// Whether databases exist in a version.
    pub(crate) fn has_databases(version: u16) -> bool {
        (Self::V2_0.0..=Self::V2_1.0).contains(&version) || version == Self::HOYO.0
    }

    /// The bits of each rate a track of floats can name.
    pub(crate) fn rates(self) -> &'static [u8] {
        const FIRST: [u8; 19] = [0, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 32];
        const SINCE: [u8; 25] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 32];
        if self == Self::V2_0 { &FIRST } else { &SINCE }
    }
}

impl Flags {
    fn bit(self, n: u32) -> bool {
        self.0 >> n & 1 != 0
    }

    pub fn has_scale(self) -> bool {
        self.bit(0)
    }

    pub fn default_scale(self) -> f32 {
        f32::from(self.bit(1))
    }

    pub fn packed_scales(self) -> bool {
        self.bit(2)
    }

    pub fn packed_translations(self) -> bool {
        self.bit(3)
    }

    pub fn rotation_format(self) -> u32 {
        self.0 >> 4 & 15
    }

    pub fn has_database(self) -> bool {
        self.bit(8)
    }

    /// Some samples are left out, and blended from their neighbours.
    pub fn is_stripped(self) -> bool {
        self.bit(10)
    }

    /// The last sample was the first again, and is left out.
    pub fn wraps(self) -> bool {
        self.bit(30)
    }
}

impl Header {
    const TAG: u32 = 0xac11_ac11;
    /// The number of the kind of transform tracks.
    pub(crate) const TRANSFORM: u8 = 12;
    /// The size and the hash, which the hash leaves out.
    const UNHASHED: usize = 8;
    /// Where the header of the tracks' own kind begins.
    pub(crate) const END: usize = 32;

    /// Read the header at the start of `bytes`. Nothing after it is looked at.
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        let [size, hash, tag, version, tracks, samples, rate, flags] = Bytes(bytes).u32s(0)?;
        if tag != Self::TAG {
            return Err(Error::Tag(tag));
        }
        let [low, high, _algorithm, kind] = version.to_le_bytes();
        let version = Version(u16::from_le_bytes([low, high]));
        if !(Version::V2_0..=Version::V2_1).contains(&version) && version != Version::HOYO {
            return Err(Error::Version(version.0));
        }
        let kind = match kind {
            0..=3 => Kind::Floats(kind + 1),
            // A vector of four, which is stored as four floats are.
            4 => Kind::Floats(4),
            Self::TRANSFORM => Kind::Transform,
            _ => return Err(Error::Kind(kind)),
        };
        let rate = f32::from_bits(rate);
        if samples > 0 && !(rate.is_finite() && rate > 0.0) {
            return Err(Error::Inconsistent("the sample rate is not a positive number"));
        }
        let (size, tracks, samples) = (size as usize, tracks as usize, samples as usize);
        Ok(Self { size, hash, version, kind, tracks, samples, rate, flags: Flags(flags) })
    }

    /// Whether the buffer's hash is that of its content. Reading tracks does not check it, as it takes longer than
    /// decoding a pose does.
    pub fn verify(&self, bytes: &[u8]) -> bool {
        bytes.get(Self::UNHASHED..self.size).is_some_and(|content| fnv1a(content) == self.hash)
    }

    /// The seconds from the first sample to the last, or back to the first where the tracks wrap.
    pub fn duration(&self) -> f32 {
        let steps = if self.flags.wraps() { self.samples } else { self.samples.saturating_sub(1) };
        if steps == 0 { 0.0 } else { steps as f32 / self.rate }
    }

    /// Whether the tracks loop: past the last sample comes the first.
    pub fn wraps(&self) -> bool {
        self.flags.wraps()
    }

    /// Whether some samples are in a database.
    pub fn has_database(&self) -> bool {
        self.flags.has_database() && (self.kind == Kind::Transform || self.version == Version::HOYO)
    }
}

pub(crate) fn fnv1a(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193))
}
