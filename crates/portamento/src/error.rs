// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use crate::{Kind, Version};

/// Why a buffer was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The buffer ends before something its headers place in it.
    Truncated,
    /// The buffer does not begin like the kind of data asked for.
    Tag(u32),
    /// The version is not one this library reads, which are ACL 2.0, ACL 2.1 and HoYoverse's.
    Version(Version),
    /// The tracks are of a kind this library does not know, by the number the format gives it.
    UnknownKind(u8),
    /// The tracks are of this kind, and another was asked for.
    OtherKind(Kind),
    /// The rotations are stored in a way this library does not read, by the number the format gives it.
    Rotation(u32),
    /// A header contradicts itself or another one.
    Inconsistent(&'static str),
    /// Part of the tracks is in a database, and none was given.
    NeedsDatabase,
    /// The database given does not hold these tracks.
    OtherDatabase,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("the data ends before what its headers describe"),
            Self::Tag(tag) => write!(f, "not the expected data: its tag is {tag:#010x}"),
            Self::Version(version) => write!(f, "{version} is not supported"),
            Self::UnknownKind(kind) => write!(f, "tracks of kind {kind} are not known"),
            Self::OtherKind(kind) => write!(f, "the buffer holds {kind}"),
            Self::Rotation(format) => write!(f, "rotation format {format} is not supported"),
            Self::Inconsistent(why) => write!(f, "the headers contradict each other: {why}"),
            Self::NeedsDatabase => f.write_str("the tracks need the database they were split into"),
            Self::OtherDatabase => f.write_str("the database does not hold these tracks"),
        }
    }
}

impl std::error::Error for Error {}
