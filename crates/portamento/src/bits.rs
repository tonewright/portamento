// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! The packed stream: big-endian, with no padding between values.

/// The most bits a packed component has. A wider one is a whole float.
pub(crate) const MOST: u32 = 23;

/// The bits of a component stored as a float.
pub(crate) const WHOLE: u32 = 32;

/// At least 57 bits of the stream from `bit` on, in the high bits. Past the stream's end they are zero.
#[inline(always)]
fn window(stream: &[u8], bit: usize) -> u64 {
    let byte = bit / 8;
    let word = match stream.get(byte..).and_then(|rest| rest.first_chunk::<8>()) {
        Some(word) => u64::from_be_bytes(*word),
        None => u64::from_be_bytes(tail(stream, byte)),
    };
    word << (bit % 8)
}

/// The stream's bytes from `byte` on, with zeros past its end.
#[cold]
#[inline(never)]
pub(crate) fn tail<const N: usize>(stream: &[u8], byte: usize) -> [u8; N] {
    let mut bytes = [0; N];
    let rest = stream.get(byte..).unwrap_or_default();
    let have = rest.len().min(N);
    bytes[..have].copy_from_slice(&rest[..have]);
    bytes
}

/// The high `bits` of a window, for any count up to 63. Shifting twice keeps a count of zero from overflowing.
#[inline(always)]
fn top(window: u64, bits: u32) -> i32 {
    ((window >> 1) >> (63 - bits)) as i32
}

/// Up to three consecutive components of up to [`MOST`] bits each.
#[inline(always)]
pub(crate) fn packed<const C: usize>(stream: &[u8], bit: usize, bits: u32) -> [i32; C] {
    // Two of the widest components fit a window, and three do not.
    let first = window(stream, bit);
    let second = if C > 2 { window(stream, bit + 2 * bits as usize) } else { 0 };
    std::array::from_fn(|n| match n {
        0 => top(first, bits),
        1 => top(first << bits, bits),
        _ => top(second, bits),
    })
}

/// Up to three consecutive whole floats.
#[inline(always)]
pub(crate) fn raw<const C: usize>(stream: &[u8], bit: usize) -> [f32; C] {
    let byte = bit / 8;
    let bytes = match stream.get(byte..).and_then(|rest| rest.first_chunk()) {
        Some(bytes) => *bytes,
        None => tail(stream, byte),
    };
    let floats = u128::from_be_bytes(bytes) << (bit % 8);
    std::array::from_fn(|n| f32::from_bits((floats >> (96 - n * WHOLE as usize)) as u32))
}
