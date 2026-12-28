// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

/// Why a buffer cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The buffer ends before something its headers place in it.
    #[error("the data ends before what its headers describe")]
    Truncated,
    /// The buffer does not begin like the kind of data asked for.
    #[error("not the expected data: its tag is {0:#010x}")]
    Tag(u32),
    /// The format's version is not one this library reads.
    #[error("version {0} is not supported")]
    Version(u16),
    /// The tracks are of another kind than the one asked for, by the number the format gives it.
    #[error("tracks of kind {0} are not the kind asked for")]
    Kind(u8),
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
