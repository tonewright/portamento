// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Little-endian reads at offsets a file supplies.

use crate::Error;

#[derive(Clone, Copy)]
pub(crate) struct Bytes<'a>(pub &'a [u8]);

impl<'a> Bytes<'a> {
    pub fn array<const N: usize>(self, at: usize) -> Result<[u8; N], Error> {
        self.0.get(at..).and_then(|rest| rest.first_chunk()).copied().ok_or(Error::Truncated)
    }

    pub fn u32(self, at: usize) -> Result<u32, Error> {
        self.array(at).map(u32::from_le_bytes)
    }

    /// `N` consecutive `u32`s.
    pub fn u32s<const N: usize>(self, at: usize) -> Result<[u32; N], Error> {
        let bytes = self.slice(at, N * 4)?;
        Ok(std::array::from_fn(|n| u32::from_le_bytes([bytes[n * 4], bytes[n * 4 + 1], bytes[n * 4 + 2], bytes[n * 4 + 3]])))
    }

    pub fn slice(self, at: usize, size: usize) -> Result<&'a [u8], Error> {
        self.0.get(at..).and_then(|rest| rest.get(..size)).ok_or(Error::Truncated)
    }

    /// Everything from an offset on.
    pub fn from(self, at: usize) -> Result<Bytes<'a>, Error> {
        self.0.get(at..).map(Bytes).ok_or(Error::Truncated)
    }
}

/// The floats of a slice whose length is a multiple of four.
pub(crate) fn floats(bytes: &[u8]) -> impl ExactSizeIterator<Item = f32> + '_ {
    bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Up to four floats, with zeros after them.
#[inline(always)]
pub(crate) fn row(bytes: &[u8]) -> [f32; 4] {
    let whole = |bytes: &[u8; 16]| std::array::from_fn(|n| f32::from_bits(u32::from_le_bytes([bytes[n * 4], bytes[n * 4 + 1], bytes[n * 4 + 2], bytes[n * 4 + 3]])));
    match bytes.first_chunk() {
        Some(bytes) => whole(bytes),
        None => {
            let mut padded = [0; 16];
            padded[..bytes.len()].copy_from_slice(bytes);
            whole(&padded)
        }
    }
}
