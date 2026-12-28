// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::bytes::Bytes;
use crate::{Error, Kind, Version};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Flags(pub u32);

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
        if tag != Self::TAG && tag != Self::TAG_1 {
            return Err(Error::Tag(tag));
        }
        let version = Version(u16::from_le_bytes([low, high]));
        if tag == Self::TAG_1 || !version.is_known() {
            return Err(Error::Version(version));
        }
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
