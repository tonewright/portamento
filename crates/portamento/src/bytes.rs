// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Little-endian reads at offsets a file supplies.

use crate::Error;

/// The size of a number, whole or not.
pub(crate) const WORD: usize = 4;

/// The size and the hash that begin a buffer. The hash covers what follows them.
pub(crate) const SEAL: usize = 2 * WORD;

#[derive(Clone, Copy)]
pub(crate) struct Bytes<'a>(pub &'a [u8]);

impl<'a> Bytes<'a> {
    pub fn u32(self, at: usize) -> Result<u32, Error> {
        self.u32s(at).map(|[value]| value)
    }

    /// `N` consecutive `u32`s.
    #[inline(always)]
    pub fn u32s<const N: usize>(self, at: usize) -> Result<[u32; N], Error> {
        let (bytes, mut values) = (self.slice(at, N * WORD)?, [0; N]);
        for (value, word) in values.iter_mut().zip(words(bytes)) {
            *value = word;
        }
        Ok(values)
    }

    #[inline(always)]
    pub fn slice(self, at: usize, size: usize) -> Result<&'a [u8], Error> {
        self.0.get(at..).and_then(|rest| rest.get(..size)).ok_or(Error::Truncated)
    }

    /// `count` rows of `size` bytes.
    pub fn rows(self, at: usize, count: usize, size: usize) -> Result<&'a [u8], Error> {
        self.slice(at, count.checked_mul(size).ok_or(Error::Truncated)?)
    }

    /// Everything from an offset on.
    pub fn from(self, at: usize) -> Result<Bytes<'a>, Error> {
        self.0.get(at..).map(Bytes).ok_or(Error::Truncated)
    }

    /// Take `size` bytes from the front.
    pub fn take(&mut self, size: usize) -> Result<&'a [u8], Error> {
        let (taken, rest) = self.0.split_at_checked(size).ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(taken)
    }
}

/// The whole words of a slice.
#[inline(always)]
pub(crate) fn words(bytes: &[u8]) -> impl ExactSizeIterator<Item = u32> + '_ {
    bytes.as_chunks::<WORD>().0.iter().map(|word| u32::from_le_bytes(*word))
}

/// As many floats as the bytes hold.
#[inline(always)]
pub(crate) fn floats<const BYTES: usize, const N: usize>(bytes: &[u8; BYTES]) -> [f32; N] {
    let words = bytes.as_chunks::<WORD>().0;
    std::array::from_fn(|n| f32::from_le_bytes(words[n]))
}

/// The first `N` bytes, with zeros after them where there are fewer.
#[inline(always)]
pub(crate) fn first<const N: usize>(bytes: &[u8]) -> [u8; N] {
    match bytes.first_chunk() {
        Some(bytes) => *bytes,
        None => padded(bytes),
    }
}

/// Fewer than `N` bytes, with zeros after them.
#[inline]
pub(crate) fn padded<const N: usize>(bytes: &[u8]) -> [u8; N] {
    let mut all = [0; N];
    all[..bytes.len()].copy_from_slice(bytes);
    all
}

/// Up to four floats, with zeros after them.
#[inline(always)]
pub(crate) fn row(bytes: &[u8]) -> [f32; 4] {
    floats(&first::<{ 4 * WORD }>(bytes))
}

/// Whether a buffer of tracks, or a database, is as it was written: whether the hash that `bytes` begin with is that of the
/// rest. Reading does not check it, as that takes longer than decoding a pose does. Samples kept in other buffers are not
/// covered.
pub fn is_intact(bytes: &[u8]) -> bool {
    // It is FNV-1a.
    const START: u32 = 0x811c_9dc5;
    const PRIME: u32 = 0x0100_0193;
    let Ok([size, hash]) = Bytes(bytes).u32s(0) else { return false };
    let content = bytes.get(SEAL..size as usize);
    content.is_some_and(|content| content.iter().fold(START, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(PRIME)) == hash)
}
