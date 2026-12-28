// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! A file of many clips, and one made for the tests with every way the original stores them.
//!
//! It is `PACK`, their count, then for each clip four sizes (transforms, floats, database, its samples), the length of its
//! name, the name, and the four parts at multiples of 16 from the file's start.

/// Clips of made-up motion, compressed by `tools/original/make.cpp`.
pub const MADE: &[u8] = include_bytes!("../made.pack");

/// What the original decodes from [`MADE`], for [`poses`].
pub const MADE_POSES: &[u8] = include_bytes!("../made.poses");

/// One clip of a pack. A part it does not have is empty.
#[derive(Clone, Copy, Debug)]
pub struct Clip<'a> {
    /// What the clip is.
    pub name: &'a str,
    /// The buffer of its transform tracks.
    pub transforms: &'a [u8],
    /// The buffer of its float tracks.
    pub floats: &'a [u8],
    /// The database that both may have part of their samples in.
    pub database: &'a [u8],
    /// The database's samples, if they are not in it.
    pub bulk: &'a [u8],
}

/// The original's poses of one clip.
#[derive(Clone, Debug)]
pub struct Poses {
    /// How many floats the transforms of a pose are: ten for each, the rotation, the translation and the scale.
    pub transforms: usize,
    /// For each pose, its time in seconds, the transforms' floats and then the values of the float tracks.
    pub rows: Vec<Vec<f32>>,
}

/// The clips of a pack.
///
/// # Panics
///
/// If `bytes` is not a whole pack.
pub fn clips(bytes: &[u8]) -> Vec<Clip<'_>> {
    let mut at = 8;
    (0..number(bytes, 4))
        .map(|_| {
            let sizes: [usize; 5] = std::array::from_fn(|n| number(bytes, at + n * 4));
            at += 20;
            let name = std::str::from_utf8(&bytes[at..at + sizes[4]]).expect("a name is text");
            at += sizes[4];
            let [transforms, floats, database, bulk] = std::array::from_fn(|n| {
                let from = at.next_multiple_of(16);
                at = from + sizes[n];
                &bytes[from..at]
            });
            Clip { name, transforms, floats, database, bulk }
        })
        .collect()
}

/// What `original dump` wrote, a clip at a time and in the order of the pack.
///
/// # Panics
///
/// If `bytes` ends early.
pub fn poses(bytes: &[u8]) -> impl Iterator<Item = Poses> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at == bytes.len() {
            return None;
        }
        let [transforms, floats, count] = std::array::from_fn(|n| number(bytes, at + n * 4));
        at += 12;
        let row = |_| {
            let size = (1 + transforms + floats) * 4;
            let row = bytes[at..at + size].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            at += size;
            row
        };
        Some(Poses { transforms, rows: (0..count).map(row).collect() })
    })
}

fn number(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")) as usize
}
