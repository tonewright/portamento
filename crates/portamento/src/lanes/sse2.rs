// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! SSE2, which every x86-64 processor has, four floats at a time. Rust asks for `unsafe` wherever a processor's feature is
//! used.
#![allow(unsafe_code)]

use super::{Eight, Places, Processor, WIDTH};
use crate::bits;
use std::arch::x86_64::*;
use std::array::from_fn;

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

#[inline(always)]
fn to_floats(ints: [i32; WIDTH]) -> Eight {
    let [a, b, c, d, e, f, g, h] = ints;
    // SAFETY: x86-64 has SSE2.
    store(unsafe { [_mm_cvtepi32_ps(_mm_setr_epi32(a, b, c, d)), _mm_cvtepi32_ps(_mm_setr_epi32(e, f, g, h))] })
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
        // SAFETY: x86-64 has SSE2.
        let [low, high] = from_fn(|half| unsafe {
            let (x, y, z, w) = (x[half], y[half], z[half], w[half]);
            let (xy, zw) = (_mm_unpacklo_ps(x, y), _mm_unpacklo_ps(z, w));
            let (xy_high, zw_high) = (_mm_unpackhi_ps(x, y), _mm_unpackhi_ps(z, w));
            [_mm_movelh_ps(xy, zw), _mm_movehl_ps(zw, xy), _mm_movelh_ps(xy_high, zw_high), _mm_movehl_ps(zw_high, xy_high)]
        });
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
    fn places(at: u32, components: u32, bits: [u8; WIDTH], raw_mark: u8) -> Places {
        let [low, high] = widened(bits);
        let low = places(at, components, low, raw_mark);
        let high = places(low.end, components, high, raw_mark);
        let mut at = [0; WIDTH];
        // SAFETY: both halves are inside the eight numbers, which can lie anywhere, and x86-64 has SSE2.
        let bits = unsafe {
            _mm_storeu_si128(at.as_mut_ptr().cast(), low.first);
            _mm_storeu_si128(at.as_mut_ptr().add(4).cast(), high.first);
            let words = _mm_packs_epi32(low.bits, high.bits);
            _mm_cvtsi128_si64(_mm_packus_epi16(words, words)).to_le_bytes()
        };
        Places { at, end: high.end, bits, raw: low.raw | high.raw << 4, powers: store([low.powers, high.powers]) }
    }

    #[inline(always)]
    fn one(stream: &[u8], first: [usize; WIDTH], bits: [u8; WIDTH]) -> Eight {
        to_floats(from_fn(|n| bits::packed::<1>(stream, first[n], u32::from(bits[n]))[0]))
    }

    #[inline(always)]
    fn three(stream: &[u8], first: [usize; WIDTH], bits: [u8; WIDTH]) -> [Eight; 3] {
        let tracks: [[i32; 3]; WIDTH] = from_fn(|n| bits::packed(stream, first[n], u32::from(bits[n])));
        from_fn(|c| to_floats(from_fn(|n| tracks[n][c])))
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
