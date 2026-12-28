// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use crate::bits;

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
    pub(crate) const V2_0: Self = Self(7);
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

    /// Whether its layout is known here.
    pub(crate) fn is_known(self) -> bool {
        (Self::V2_0..=Self::V2_1).contains(&self) || self == Self::HOYO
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
