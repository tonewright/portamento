// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! AVX2: eight floats in one register, a shift of its own for each, and any bytes to any place.
#![allow(unsafe_code)]

use super::{Baseline, Eight, Places, Processor, Work, WIDTH};
use crate::bits::{tail, MOST};
use std::arch::x86_64::*;

/// `lanes` keeps it to itself, and names it as the processor of a [`Work`] in [`Avx2::run`] alone, so its methods run where
/// AVX2 is.
#[derive(Clone, Copy)]
pub struct Avx2;

impl Avx2 {
    #[inline]
    pub fn is_here() -> bool {
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi2")
    }

    /// Do `work` with AVX2, on a processor where it [is](Self::is_here).
    #[inline]
    pub fn run(work: impl Work) {
        #[target_feature(enable = "avx2,bmi2")]
        fn with_it(work: impl Work) {
            work.run::<Avx2>();
        }
        assert!(Self::is_here());
        // SAFETY: the processor has both features.
        unsafe { with_it(work) }
    }
}

/// How to take three components out of 16 bytes.
#[derive(Clone, Copy)]
#[repr(C, align(32))]
struct Moves {
    /// The four bytes each component begins in, the last one first, which makes them little-endian.
    bytes: [u8; 16],
    /// The bits before it in the first of them, in four bytes each.
    before: [u8; 16],
}

/// One for each number of bits a component, times eight, and the bits before the first one in its byte.
static MOVES: [Moves; 256] = {
    // A byte with its high bit set is moved nowhere, and leaves a zero.
    let mut all = [Moves { bytes: [0x80; 16], before: [0; 16] }; 256];
    let mut n = 0;
    while n <= MOST as usize * 8 + 7 {
        let mut c = 0;
        while c < 3 {
            let bit = n % 8 + c * (n / 8);
            all[n].before[c * 4] = (bit % 8) as u8;
            let mut byte = 0;
            while byte < 4 {
                all[n].bytes[c * 4 + byte] = (bit / 8 + 3 - byte) as u8;
                byte += 1;
            }
            c += 1;
        }
        n += 1;
    }
    all
};

#[inline(always)]
fn load(floats: &Eight) -> __m256 {
    // SAFETY: the reference is to eight floats, aligned to 32 bytes, and the processor has AVX2.
    unsafe { _mm256_load_ps(floats.0.as_ptr()) }
}

#[inline(always)]
fn store(v: __m256) -> Eight {
    let mut floats = Eight::default();
    // SAFETY: there is room for eight floats, aligned to 32 bytes, and the processor has AVX2.
    unsafe { _mm256_store_ps(floats.0.as_mut_ptr(), v) };
    floats
}

#[inline(always)]
fn unaligned(bytes: &[u8; 16]) -> __m128i {
    // SAFETY: the reference is to 16 bytes, which can lie anywhere.
    unsafe { _mm_loadu_si128(bytes.as_ptr().cast()) }
}

/// The stream's 16 bytes from `at` on, with zeros past its end.
#[inline(always)]
fn sixteen(stream: &[u8], at: usize) -> __m128i {
    // One comparison, where a slice's own methods take two.
    if at < stream.len().saturating_sub(15) {
        // SAFETY: at least 16 bytes follow `at`.
        unsafe { _mm_loadu_si128(stream.as_ptr().add(at).cast()) }
    } else {
        unaligned(&tail(stream, at))
    }
}

#[inline(always)]
fn both(low: &[u8; 16], high: &[u8; 16]) -> __m256i {
    // SAFETY: the references are to 16 bytes each, which can lie anywhere, and the processor has AVX2.
    unsafe { _mm256_loadu2_m128i(high.as_ptr().cast(), low.as_ptr().cast()) }
}

/// The three components of two tracks, each in the high bits of a lane of its own.
#[inline(always)]
fn aligned(stream: &[u8], ([first, second], bits): ([usize; 2], [u8; 2])) -> __m256 {
    // There are never as many as 32 bits, but the compiler needs to see that the place is inside.
    let low = &MOVES[usize::from(bits[0] % 32) * 8 + first % 8];
    let high = &MOVES[usize::from(bits[1] % 32) * 8 + second % 8];
    // SAFETY: the processor has AVX2.
    unsafe {
        let stream = _mm256_inserti128_si256::<1>(_mm256_castsi128_si256(sixteen(stream, first / 8)), sixteen(stream, second / 8));
        let bytes = _mm256_shuffle_epi8(stream, both(&low.bytes, &high.bytes));
        _mm256_castsi256_ps(_mm256_sllv_epi32(bytes, both(&low.before, &high.before)))
    }
}

macro_rules! binary {
    ($($name:ident $intrinsic:ident),*) => {$(
        #[inline(always)]
        fn $name(a: Eight, b: Eight) -> Eight {
            // SAFETY: the processor has AVX2.
            store(unsafe { $intrinsic(load(&a), load(&b)) })
        }
    )*};
}

// Everything is `inline(always)`, as a function that is called instead passes its registers through memory.
impl Processor for Avx2 {
    binary!(add _mm256_add_ps, sub _mm256_sub_ps, mul _mm256_mul_ps, div _mm256_div_ps, and _mm256_and_ps, xor _mm256_xor_ps);

    #[inline(always)]
    fn and_not(a: Eight, b: Eight) -> Eight {
        // SAFETY: the processor has AVX2.
        store(unsafe { _mm256_andnot_ps(load(&b), load(&a)) })
    }

    #[inline(always)]
    fn equal(a: Eight, b: Eight) -> Eight {
        // SAFETY: the processor has AVX2.
        store(unsafe { _mm256_cmp_ps::<_CMP_EQ_OQ>(load(&a), load(&b)) })
    }

    #[inline(always)]
    fn sqrt(a: Eight) -> Eight {
        // SAFETY: the processor has AVX2.
        store(unsafe { _mm256_sqrt_ps(load(&a)) })
    }

    #[inline(always)]
    fn from_bytes(bytes: [u8; WIDTH]) -> Eight {
        // SAFETY: the processor has AVX2.
        store(unsafe { _mm256_cvtepi32_ps(_mm256_cvtepu8_epi32(_mm_cvtsi64_si128(i64::from_le_bytes(bytes)))) })
    }

    #[inline(always)]
    fn transposed(components: [Eight; 4]) -> [[f32; 4]; WIDTH] {
        let [x, y, z, w] = components.map(|component| load(&component));
        // SAFETY: the processor has AVX2, and each store is to an array of four floats, which can lie anywhere.
        unsafe {
            let (xy, zw) = (_mm256_unpacklo_ps(x, y), _mm256_unpacklo_ps(z, w));
            let (xy_high, zw_high) = (_mm256_unpackhi_ps(x, y), _mm256_unpackhi_ps(z, w));
            // Each has a vector of the first four, and one of the last four.
            let pairs = [
                _mm256_shuffle_ps::<0b01_00_01_00>(xy, zw),
                _mm256_shuffle_ps::<0b11_10_11_10>(xy, zw),
                _mm256_shuffle_ps::<0b01_00_01_00>(xy_high, zw_high),
                _mm256_shuffle_ps::<0b11_10_11_10>(xy_high, zw_high),
            ];
            let mut vectors = [[0.0; 4]; WIDTH];
            for (n, pair) in pairs.into_iter().enumerate() {
                _mm_storeu_ps(vectors[n].as_mut_ptr(), _mm256_castps256_ps128(pair));
                _mm_storeu_ps(vectors[n + 4].as_mut_ptr(), _mm256_extractf128_ps::<1>(pair));
            }
            vectors
        }
    }

    #[inline(always)]
    fn places(at: u32, components: u32, bits: [u8; WIDTH], raw_mark: u8) -> Places {
        Baseline::places(at, components, bits, raw_mark)
    }

    #[inline(always)]
    fn one(stream: &[u8], first: [usize; WIDTH], bits: [u8; WIDTH]) -> Eight {
        Baseline::one(stream, first, bits)
    }

    #[inline(always)]
    fn three(stream: &[u8], first: [usize; WIDTH], bits: [u8; WIDTH]) -> [Eight; 3] {
        // SAFETY: the processor has AVX2.
        unsafe {
            let pair = [0, 1, 2, 3].map(|n| ([first[n], first[n + 4]], [bits[n], bits[n + 4]]));
            let (a, b) = (aligned(stream, pair[0]), aligned(stream, pair[1]));
            let (c, d) = (aligned(stream, pair[2]), aligned(stream, pair[3]));
            let (ab, cd) = (_mm256_unpacklo_ps(a, b), _mm256_unpacklo_ps(c, d));
            let (ab_high, cd_high) = (_mm256_unpackhi_ps(a, b), _mm256_unpackhi_ps(c, d));
            let components = [
                _mm256_shuffle_ps::<0b01_00_01_00>(ab, cd),
                _mm256_shuffle_ps::<0b11_10_11_10>(ab, cd),
                _mm256_shuffle_ps::<0b01_00_01_00>(ab_high, cd_high),
            ];
            // A shift by all 32 bits leaves nothing, as it should where there are none.
            let bits = _mm256_cvtepu8_epi32(_mm_cvtsi64_si128(i64::from_le_bytes(bits)));
            let after = _mm256_sub_epi32(_mm256_set1_epi32(32), bits);
            let numbers = [0, 1, 2].map(|n| _mm256_srlv_epi32(_mm256_castps_si256(components[n]), after));
            [
                store(_mm256_cvtepi32_ps(numbers[0])),
                store(_mm256_cvtepi32_ps(numbers[1])),
                store(_mm256_cvtepi32_ps(numbers[2])),
            ]
        }
    }
}
