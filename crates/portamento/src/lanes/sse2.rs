// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! SSE2, which every x86-64 processor has, four floats at a time. Rust asks for `unsafe` wherever a processor's feature is
//! used.
#![allow(unsafe_code)]

use super::{Eight, Places, Processor, Spots, WIDTH};
use crate::bits;
use std::arch::x86_64::*;

#[derive(Clone, Copy)]
pub struct Sse2;

type Halves = [__m128; 2];

#[inline(always)]
fn load(floats: &Eight) -> Halves {
    // SAFETY: both halves are inside the eight floats, which are aligned to 32 bytes.
    unsafe { [_mm_load_ps(floats.0.as_ptr()), _mm_load_ps(floats.0.as_ptr().add(4))] }
}

#[inline(always)]
fn store([low, high]: Halves) -> Eight {
    let mut floats = Eight::default();
    // SAFETY: both halves are inside the eight floats, which are aligned to 32 bytes.
    unsafe {
        _mm_store_ps(floats.0.as_mut_ptr(), low);
        _mm_store_ps(floats.0.as_mut_ptr().add(4), high);
    }
    floats
}

macro_rules! binary {
    ($($name:ident $intrinsic:ident),*) => {$(
        #[inline(always)]
        fn $name(a: Eight, b: Eight) -> Eight {
            let (a, b) = (load(&a), load(&b));
            // SAFETY: x86-64 has SSE2.
            store(unsafe { [$intrinsic(a[0], b[0]), $intrinsic(a[1], b[1])] })
        }
    )*};
}

impl Processor for Sse2 {
    binary!(add _mm_add_ps, sub _mm_sub_ps, mul _mm_mul_ps, div _mm_div_ps, and _mm_and_ps, xor _mm_xor_ps, equal _mm_cmpeq_ps);

    #[inline(always)]
    fn and_not(a: Eight, b: Eight) -> Eight {
        let (a, b) = (load(&a), load(&b));
        // SAFETY: x86-64 has SSE2.
        store(unsafe { [_mm_andnot_ps(b[0], a[0]), _mm_andnot_ps(b[1], a[1])] })
    }

    #[inline(always)]
    fn sqrt(a: Eight) -> Eight {
        // SAFETY: x86-64 has SSE2.
        store(load(&a).map(|half| unsafe { _mm_sqrt_ps(half) }))
    }

    #[inline(always)]
    fn from_bytes(bytes: [u8; WIDTH]) -> Eight {
        // SAFETY: x86-64 has SSE2.
        store(widened(bytes).map(|half| unsafe { _mm_cvtepi32_ps(half) }))
    }

    #[inline(always)]
    fn transposed(components: [Eight; 4]) -> [[f32; 4]; WIDTH] {
        let [x, y, z, w] = components.map(|component| load(&component));
        let (low, high) = (turned([x[0], y[0], z[0], w[0]]), turned([x[1], y[1], z[1], w[1]]));
        let vector = |vector: __m128| {
            let mut floats = [0.0; 4];
            // SAFETY: the array has room for the four floats, which can lie anywhere.
            unsafe { _mm_storeu_ps(floats.as_mut_ptr(), vector) };
            floats
        };
        let ([a, b, c, d], [e, f, g, h]) = (low.map(vector), high.map(vector));
        [a, b, c, d, e, f, g, h]
    }

    #[inline(always)]
    fn components(vectors: [[f32; 4]; WIDTH]) -> [Eight; 4] {
        // SAFETY: each array has four floats, which can lie anywhere.
        let [a, b, c, d, e, f, g, h] = vectors.map(|vector| unsafe { _mm_loadu_ps(vector.as_ptr()) });
        let ([x, y, z, w], [x_high, y_high, z_high, w_high]) = (turned([a, b, c, d]), turned([e, f, g, h]));
        [store([x, x_high]), store([y, y_high]), store([z, z_high]), store([w, w_high])]
    }

    #[inline(always)]
    fn places(at: u32, components: u32, bits: [u8; WIDTH], raw_mark: u8) -> Places {
        let [low, high] = widened(bits);
        let low = places(at, components, low, raw_mark);
        let high = places(low.end, components, high, raw_mark);
        let byte = at / 8;
        // Shifts by three divide and multiply by the eight bits of a byte.
        // SAFETY: x86-64 has SSE2.
        let (after, form) = unsafe {
            let (start, inside) = (_mm_set1_epi32((byte * 8) as i32), _mm_set1_epi32(7));
            let after = |four: &Four| _mm_srli_epi32::<3>(_mm_sub_epi32(four.first, start));
            let form = |four: &Four| _mm_or_si128(_mm_slli_epi32::<3>(four.bits), _mm_and_si128(four.first, inside));
            (narrowed([after(&low), after(&high)]), narrowed([form(&low), form(&high)]))
        };
        let spots = Spots { byte, after, form };
        Places { spots, end: high.end, raw: low.raw | high.raw << 4, powers: store([low.powers, high.powers]) }
    }

    #[inline(always)]
    fn from_ints([a, b, c, d, e, f, g, h]: [i32; WIDTH]) -> Eight {
        // SAFETY: x86-64 has SSE2.
        store(unsafe { [_mm_cvtepi32_ps(_mm_setr_epi32(a, b, c, d)), _mm_cvtepi32_ps(_mm_setr_epi32(e, f, g, h))] })
    }
}

/// Rows to columns.
#[inline(always)]
fn turned([a, b, c, d]: [__m128; 4]) -> [__m128; 4] {
    // SAFETY: x86-64 has SSE2.
    unsafe {
        let (ab, cd) = (_mm_unpacklo_ps(a, b), _mm_unpacklo_ps(c, d));
        let (ab_high, cd_high) = (_mm_unpackhi_ps(a, b), _mm_unpackhi_ps(c, d));
        [_mm_movelh_ps(ab, cd), _mm_movehl_ps(cd, ab), _mm_movelh_ps(ab_high, cd_high), _mm_movehl_ps(cd_high, ab_high)]
    }
}

/// Eight bytes as eight numbers.
#[inline(always)]
fn widened(bytes: [u8; WIDTH]) -> [__m128i; 2] {
    // SAFETY: x86-64 has SSE2.
    unsafe {
        let none = _mm_setzero_si128();
        let words = _mm_unpacklo_epi8(_mm_cvtsi64_si128(i64::from_le_bytes(bytes)), none);
        [_mm_unpacklo_epi16(words, none), _mm_unpackhi_epi16(words, none)]
    }
}

/// Eight numbers that fit a byte each, as bytes.
#[inline(always)]
fn narrowed([low, high]: [__m128i; 2]) -> [u8; WIDTH] {
    // SAFETY: x86-64 has SSE2.
    unsafe {
        let words = _mm_packs_epi32(low, high);
        _mm_cvtsi128_si64(_mm_packus_epi16(words, words)).to_le_bytes()
    }
}

/// Half of [`Places`].
struct Four {
    first: __m128i,
    end: u32,
    bits: __m128i,
    raw: u8,
    powers: __m128,
}

#[inline(always)]
fn places(at: u32, components: u32, bits: __m128i, raw_mark: u8) -> Four {
    // SAFETY: x86-64 has SSE2.
    unsafe {
        let raw = _mm_cmpeq_epi32(bits, _mm_set1_epi32(i32::from(raw_mark)));
        let unpacked = _mm_or_si128(raw, _mm_cmpgt_epi32(bits, _mm_set1_epi32(bits::MOST as i32)));
        let packed = _mm_andnot_si128(unpacked, bits);
        // The exponent of a float is offset by 127, and is above the 23 bits that follow the point.
        let powers = _mm_slli_epi32::<23>(_mm_add_epi32(packed, _mm_set1_epi32(127)));
        let of_one = _mm_or_si128(packed, _mm_and_si128(raw, _mm_set1_epi32(bits::WHOLE as i32)));
        // Both factors fit 16 bits.
        let sizes = _mm_madd_epi16(of_one, _mm_set1_epi32(components as i32));
        // Each size, and those of all before it.
        let pairs = _mm_add_epi32(sizes, _mm_slli_si128::<4>(sizes));
        let sums = _mm_add_epi32(pairs, _mm_slli_si128::<8>(pairs));
        let first = _mm_add_epi32(_mm_set1_epi32(at as i32), _mm_slli_si128::<4>(sums));
        let end = at.wrapping_add(_mm_cvtsi128_si32(_mm_shuffle_epi32::<0b11>(sums)) as u32);
        let raw = _mm_movemask_ps(_mm_castsi128_ps(raw)) as u8;
        Four { first, end, bits: packed, raw, powers: _mm_castsi128_ps(powers) }
    }
}
