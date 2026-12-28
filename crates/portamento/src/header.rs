// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use crate::bits;
use crate::bytes::{is_intact, Bytes};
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

/// A version of the format. It prints as the version of ACL it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub(crate) u16);

/// What a track is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// A rotation, a translation and a scale.
    Transform,
    /// This many floats, one to four.
    Floats(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Flags(pub u32);

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Transform => f.write_str("transforms"),
            Self::Floats(width) => write!(f, "tracks of {width} floats"),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let name = match self.0 {
            3 => "ACL 1.1",
            4 => "ACL 1.2",
            5 => "ACL 1.3",
            7 => "ACL 2.0",
            8..=10 => "ACL 2.1",
            11..=13 => "ACL 2.2",
            100 => "HoYoverse's ACL 2.1",
            other => return write!(f, "version {other} of ACL's format"),
        };
        f.write_str(name)
    }
}

impl Version {
    const V2_0: Self = Self(7);
    /// The first with more numbers of bits to choose from, and with 31 to mark a whole float.
    const MORE_BITS: Self = Self(9);
    /// The last whose layout is known here.
    const V2_1: Self = Self(10);
    /// HoYoverse's own, whose floats can be split into a database.
    pub(crate) const HOYO: Self = Self(100);

    /// The number the format gives it.
    pub fn number(self) -> u16 {
        self.0
    }

    /// The version of a number, if its layout is known here.
    pub(crate) fn known(number: u16) -> Result<Self, Error> {
        let version = Self(number);
        if (Self::V2_0..=Self::V2_1).contains(&version) || version == Self::HOYO { Ok(version) } else { Err(Error::Version(version)) }
    }

    /// The number of bits that marks a transform's component as a whole float.
    pub(crate) fn raw_mark(self) -> u8 {
        if self >= Self::MORE_BITS && self != Self::HOYO { 31 } else { bits::WHOLE as u8 }
    }

    /// The bits of each rate a track of floats can name.
    pub(crate) fn rates(self) -> &'static [u8] {
        const FIRST: [u8; 19] = [0, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 32];
        const SINCE: [u8; 25] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 32];
        // The original takes the later ones for version 8 too. Its clips say otherwise: only the first add up to the size of
        // a sample that they state.
        if self < Self::MORE_BITS { &FIRST } else { &SINCE }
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

    /// A track at rest is where one without a value would be, and not at a default of its own.
    fn has_plain_defaults(self) -> bool {
        self.bit(9)
    }

    /// Some samples are left out, and blended from their neighbours.
    pub fn is_stripped(self) -> bool {
        self.bit(10)
    }

    /// The last sample was the first again, and is left out.
    fn wraps(self) -> bool {
        self.bit(30)
    }
}

impl Header {
    const TAG: u32 = 0xac11_ac11;
    /// The tag of a clip of ACL 1, which has its version in the same place.
    const TAG_1: u32 = 0xac10_ac10;
    /// The number of the kind of transform tracks.
    const TRANSFORM: u8 = 12;
    /// Where the header of the tracks' own kind begins.
    pub(crate) const END: usize = 32;

    /// Read the header at the start of `bytes`. Nothing after it is looked at.
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        let [size, hash, tag, version, tracks, samples, rate, flags] = Bytes(bytes).u32s(0)?;
        let [low, high, _algorithm, kind] = version.to_le_bytes();
        let version = u16::from_le_bytes([low, high]);
        let version = match tag {
            Self::TAG => Version::known(version)?,
            Self::TAG_1 => return Err(Error::Version(Version(version))),
            _ => return Err(Error::Tag(tag)),
        };
        let kind = match kind {
            0..=3 => Kind::Floats(kind + 1),
            // A vector of four, which is stored as four floats are.
            4 => Kind::Floats(4),
            Self::TRANSFORM => Kind::Transform,
            _ => return Err(Error::UnknownKind(kind)),
        };
        let (rate, flags) = (f32::from_bits(rate), Flags(flags));
        let (size, tracks, samples) = (size as usize, tracks as usize, samples as usize);
        let header = Self { size, hash, version, kind, tracks, samples, rate, flags };
        if samples > 0 && !(rate > 0.0 && rate.is_finite() && header.duration().is_finite()) {
            return Err(Error::Inconsistent("the sample rate is not a number of samples a second"));
        }
        Ok(header)
    }

    /// Whether the hash of the buffer that `bytes` begins with is that of its content. Reading tracks does not check it, as
    /// that takes longer than decoding a pose does.
    pub fn verify(bytes: &[u8]) -> bool {
        is_intact(bytes)
    }

    /// The seconds from the first sample to the last, or back to the first where the tracks [wrap](Self::wraps).
    pub fn duration(&self) -> f32 {
        let steps = if self.wraps() { self.samples } else { self.samples.saturating_sub(1) };
        if steps == 0 { 0.0 } else { steps as f32 / self.rate }
    }

    /// Whether the tracks loop: between the last sample and the [end](Self::duration), they go back to the first. A time past
    /// the end still gives the end, so to repeat a clip, pass the remainder of the time by its duration.
    pub fn wraps(&self) -> bool {
        // The flag has no meaning in 2.0.
        self.flags.wraps() && self.version != Version::V2_0
    }

    /// Whether some samples are in a [`Database`](crate::Database).
    pub fn has_database(&self) -> bool {
        self.flags.has_database() && (self.kind == Kind::Transform || self.version == Version::HOYO)
    }

    /// Whether a bone the clip has no value for has no rotation, no translation and a scale of one, or of zero in a clip that
    /// is added to another.
    ///
    /// If not, the clip was made for a skeleton in a certain pose, and leaves out what is as in that pose: give it to
    /// [`Transforms::rest_at`](crate::Transforms::rest_at).
    pub fn has_plain_rest(&self) -> bool {
        // The flag has no meaning in 2.0.
        self.flags.has_plain_defaults() || self.version == Version::V2_0
    }
}
