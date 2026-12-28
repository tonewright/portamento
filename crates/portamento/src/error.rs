// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Kind, Version};

/// Why a buffer was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The buffer ends before something its headers place in it.
    #[error("the data ends before what its headers describe")]
    Truncated,
    /// The buffer does not begin like the kind of data asked for.
    #[error("not the expected data: its tag is {0:#010x}")]
    Tag(u32),
    /// The version is not one this library reads, which are ACL 2.0, ACL 2.1 and HoYoverse's.
    #[error("{0} is not supported")]
    Version(Version),
    /// The tracks are of a kind this library does not know, by the number the format gives it.
    #[error("tracks of kind {0} are not known")]
    UnknownKind(u8),
    /// The tracks are of this kind, and another was asked for.
    #[error("the buffer holds {0}")]
    OtherKind(Kind),
    /// The rotations are stored in a way this library does not read, by the number the format gives it.
    #[error("rotation format {0} is not supported")]
    Rotation(u32),
    /// A header contradicts itself or another one.
    #[error("the headers contradict each other: {0}")]
    Inconsistent(&'static str),
    /// Part of the tracks is in a database, and none was given.
    #[error("the tracks need the database they were split into")]
    NeedsDatabase,
    /// The database given does not hold these tracks.
    #[error("the database does not hold these tracks")]
    OtherDatabase,
}
