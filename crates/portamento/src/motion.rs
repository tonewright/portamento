// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which tracks are at rest, constant or moving.

use crate::bytes::{words, Bytes, WORD};
use crate::Error;

/// How many tracks a word is about, in two bits each, the first in the highest. The low one says constant, and the high one
/// moving.
const IN_WORD: usize = 16;
const ALL_CONSTANT: u32 = 0x5555_5555;
const ALL_MOVING: u32 = 0xaaaa_aaaa;

/// What a row of tracks does, as it is stored.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Motion<'a>(&'a [u8]);

impl<'a> Motion<'a> {
    /// The bytes it takes for so many tracks.
    pub fn size(tracks: usize) -> usize {
        tracks.div_ceil(IN_WORD) * WORD
    }

    /// Read it for so many tracks, from an offset in `source` on.
    pub fn read(source: Bytes<'a>, at: usize, tracks: usize) -> Result<Self, Error> {
        let bytes = source.slice(at, Self::size(tracks))?;
        if words(bytes).any(|word| word & word >> 1 & ALL_CONSTANT != 0) {
            return Err(Error::Inconsistent("a track is both constant and moving"));
        }
        let in_last = tracks % IN_WORD;
        if in_last > 0 && words(bytes).last().is_some_and(|word| word << (2 * in_last) != 0) {
            return Err(Error::Inconsistent("a track past the last is not at rest"));
        }
        Ok(Self(bytes))
    }

    /// Add the number of each moving track.
    #[inline]
    pub fn moving(self, to: &mut Vec<u32>) {
        self.each(|word| word & ALL_MOVING, |track| to.push(track as u32));
    }

    /// Give each constant track its value. Whether each of them had one.
    #[inline(always)]
    pub fn place<T, V>(self, mut values: impl Iterator<Item = V>, to: &mut [T], set: impl Fn(&mut T, V)) -> bool {
        let mut all = true;
        self.each(
            |word| word & ALL_CONSTANT,
            |track| match (to.get_mut(track), values.next()) {
                (Some(to), Some(value)) => set(to, value),
                _ => all = false,
            },
        );
        all
    }

    /// Go through the tracks that are neither constant nor moving, and some past the last.
    pub fn at_rest(self, with: impl FnMut(usize)) {
        self.each(|word| !(word | word >> 1) & ALL_CONSTANT, with);
    }

    /// Go through the tracks that have a bit in what `of` leaves of their word.
    #[inline(always)]
    fn each(self, of: impl Fn(u32) -> u32, mut with: impl FnMut(usize)) {
        for (n, word) in words(self.0).enumerate() {
            // The first track in the lowest bits, as taking the lowest bit away does not wait for where it was.
            let mut left = of(word).reverse_bits();
            while left != 0 {
                with(n * IN_WORD + left.trailing_zeros() as usize / 2);
                left &= left - 1;
            }
        }
    }
}
