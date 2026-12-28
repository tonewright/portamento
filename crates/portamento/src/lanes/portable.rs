// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plain arithmetic, for any processor. The others are tested against it.

use super::{Eight, Places, Processor, WIDTH};
use crate::bits;
use std::array::from_fn;

#[derive(Clone, Copy)]
pub struct Portable;

#[inline(always)]
fn each(a: Eight, b: Eight, with: impl Fn(f32, f32) -> f32) -> Eight {
    Eight(from_fn(|n| with(a.0[n], b.0[n])))
}

#[inline(always)]
fn each_bits(a: Eight, b: Eight, with: impl Fn(u32, u32) -> u32) -> Eight {
    each(a, b, |a, b| f32::from_bits(with(a.to_bits(), b.to_bits())))
}

impl Processor for Portable {
    #[inline(always)]
    fn add(a: Eight, b: Eight) -> Eight {
        each(a, b, |a, b| a + b)
    }

    #[inline(always)]
    fn sub(a: Eight, b: Eight) -> Eight {
        each(a, b, |a, b| a - b)
    }

    #[inline(always)]
    fn mul(a: Eight, b: Eight) -> Eight {
        each(a, b, |a, b| a * b)
    }

    #[inline(always)]
    fn div(a: Eight, b: Eight) -> Eight {
        each(a, b, |a, b| a / b)
    }

    #[inline(always)]
    fn sqrt(a: Eight) -> Eight {
        Eight(a.0.map(f32::sqrt))
    }

    #[inline(always)]
    fn and(a: Eight, b: Eight) -> Eight {
        each_bits(a, b, |a, b| a & b)
    }

    #[inline(always)]
    fn xor(a: Eight, b: Eight) -> Eight {
        each_bits(a, b, |a, b| a ^ b)
    }

    #[inline(always)]
    fn and_not(a: Eight, b: Eight) -> Eight {
        each_bits(a, b, |a, b| a & !b)
    }

    #[inline(always)]
    fn equal(a: Eight, b: Eight) -> Eight {
        each(a, b, |a, b| f32::from_bits(if a == b { u32::MAX } else { 0 }))
    }

    #[inline(always)]
    fn from_bytes(bytes: [u8; WIDTH]) -> Eight {
        Eight(bytes.map(f32::from))
    }

    #[inline(always)]
    fn transposed(components: [Eight; 4]) -> [[f32; 4]; WIDTH] {
        from_fn(|n| components.map(|component| component.0[n]))
    }

    #[inline(always)]
    fn places(mut at: u32, components: u32, bits: [u8; WIDTH], raw_mark: u8) -> Places {
        let (mut first, mut raw, mut powers) = ([0; WIDTH], 0, Eight([1.0; WIDTH]));
        let mut packed = [0; WIDTH];
        for (n, bits) in bits.into_iter().enumerate() {
            first[n] = at;
            if bits == raw_mark {
                raw |= 1 << n;
                at = at.wrapping_add(components * bits::WHOLE);
            } else if u32::from(bits) <= bits::MOST {
                packed[n] = bits;
                powers.0[n] = (1u32 << bits) as f32;
                at = at.wrapping_add(components * u32::from(bits));
            }
        }
        Places { at: first, end: at, bits: packed, raw, powers }
    }

    #[inline(always)]
    fn one(stream: &[u8], first: [usize; WIDTH], bits: [u8; WIDTH]) -> Eight {
        Eight(from_fn(|n| bits::packed::<1>(stream, first[n], u32::from(bits[n]))[0] as f32))
    }

    #[inline(always)]
    fn three(stream: &[u8], first: [usize; WIDTH], bits: [u8; WIDTH]) -> [Eight; 3] {
        let tracks: [[i32; 3]; WIDTH] = from_fn(|n| bits::packed(stream, first[n], u32::from(bits[n])));
        from_fn(|c| Eight(from_fn(|n| tracks[n][c] as f32)))
    }
}
