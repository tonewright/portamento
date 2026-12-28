// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! AVX2: eight floats in one register, a shift of its own for each, and any bytes to any place.
#![allow(unsafe_code)]

use super::{Baseline, Eight, Places, Processor, Spots, Work, WIDTH};
use crate::bits::MOST;
use crate::bytes::padded;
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

/// One for each [form](Spots::form).
static MOVES: [Moves; 256] = {
    // A byte with its high bit set is moved nowhere, and leaves a zero.
    let mut all = [Moves { bytes: [0x80; 16], before: [0; 16] }; 256];
    let mut n = 0;
    // The last form is that of the widest component, seven bits into its byte.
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
fn both(low: &[u8; 16], high: &[u8; 16]) -> __m256i {
    // SAFETY: the references are to 16 bytes each, which can lie anywhere, and the processor has AVX2.
    unsafe { _mm256_loadu2_m128i(high.as_ptr().cast(), low.as_ptr().cast()) }
}

/// The bytes that eight packed values are taken from together. Even the last of eight that are four whole floats each begins
/// before byte [`FARTHEST`].
const WINDOW: usize = FARTHEST + 16;
const FARTHEST: usize = 128;

/// A one in each of eight bytes.
const EACH: u64 = 0x0101_0101_0101_0101;

/// The part of eight [forms](Spots::form) that says how many bits are before a track in its byte.
const BEFORE: u64 = 7 * EACH;

/// For a shuffle: the first two floats of one half and then those of the other, or the last two of each.
const FIRST_TWO: i32 = 0b01_00_01_00;
const LAST_TWO: i32 = 0b11_10_11_10;

/// The three components of two tracks, each in the high bits of a lane of its own. Each track has a byte that says where in
/// the window it begins, and one that says which [`MOVES`] are its own.
#[inline(always)]
fn aligned(window: &[u8; WINDOW], after: u64, forms: u64, track: usize) -> __m256 {
    let sixteen = |n: usize| window[(after >> (n * 8)) as usize % FARTHEST..].first_chunk().unwrap_or(&[0; 16]);
    let moves = |n: usize| &MOVES[usize::from((forms >> (n * 8)) as u8)];
    let (low, high) = (moves(track), moves(track + 4));
    // SAFETY: the processor has AVX2.
    unsafe {
        let bytes = _mm256_shuffle_epi8(both(sixteen(track), sixteen(track + 4)), both(&low.bytes, &high.bytes));
        _mm256_castsi256_ps(_mm256_sllv_epi32(bytes, both(&low.before, &high.before)))
    }
}

/// The numbers in the high bits of each lane, all but the lowest `unused`.
#[inline(always)]
fn numbers(high: __m256, unused: __m256i) -> Eight {
    // SAFETY: the processor has AVX2.
    store(unsafe { _mm256_cvtepi32_ps(_mm256_srlv_epi32(_mm256_castps_si256(high), unused)) })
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
        let [x, y, z, w] = [load(&components[0]), load(&components[1]), load(&components[2]), load(&components[3])];
        // SAFETY: the processor has AVX2, and each store is to an array of four floats, which can lie anywhere.
        unsafe {
            let (xy, zw) = (_mm256_unpacklo_ps(x, y), _mm256_unpacklo_ps(z, w));
            let (xy_high, zw_high) = (_mm256_unpackhi_ps(x, y), _mm256_unpackhi_ps(z, w));
            // Each has a vector of the first four, and one of the last four.
            let pairs = [
                _mm256_shuffle_ps::<FIRST_TWO>(xy, zw),
                _mm256_shuffle_ps::<LAST_TWO>(xy, zw),
                _mm256_shuffle_ps::<FIRST_TWO>(xy_high, zw_high),
                _mm256_shuffle_ps::<LAST_TWO>(xy_high, zw_high),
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
    fn components(vectors: [[f32; 4]; WIDTH]) -> [Eight; 4] {
        Baseline::components(vectors)
    }

    #[inline(always)]
    fn places(at: u32, components: u32, bits: [u8; WIDTH], raw_mark: u8) -> Places {
        Baseline::places(at, components, bits, raw_mark)
    }

    #[inline(always)]
    fn from_ints(ints: [i32; WIDTH]) -> Eight {
        Baseline::from_ints(ints)
    }

    #[inline(always)]
    fn three(stream: &[u8], from: usize, spots: &Spots) -> [Eight; 3] {
        let start = from / 8 + spots.byte as usize;
        let past_the_end;
        let rest = stream.get(start..).unwrap_or_default();
        let window = match rest.first_chunk() {
            Some(window) => window,
            None => {
                past_the_end = padded(rest);
                &past_the_end
            }
        };
        // A sample can begin inside a byte, which moves every track by as many bits, and some of them into the next byte.
        let (after, form) = (u64::from_le_bytes(spots.after), u64::from_le_bytes(spots.form));
        let before = (form & BEFORE) + (from % 8) as u64 * EACH;
        let (after, forms) = (after + (before >> 3 & EACH), form & !BEFORE | before & BEFORE);
        // Each half has four tracks, so that turning rows to columns inside the halves gives them in order.
        let (a, b) = (aligned(window, after, forms, 0), aligned(window, after, forms, 1));
        let (c, d) = (aligned(window, after, forms, 2), aligned(window, after, forms, 3));
        // SAFETY: the processor has AVX2.
        unsafe {
            let (ab, cd) = (_mm256_unpacklo_ps(a, b), _mm256_unpacklo_ps(c, d));
            let (ab_high, cd_high) = (_mm256_unpackhi_ps(a, b), _mm256_unpackhi_ps(c, d));
            // A form is eight times the bits of a component, and the bits before it. A shift by all 32 bits leaves nothing, as it
            // should where a component has none.
            let bits = _mm256_srli_epi32::<3>(_mm256_cvtepu8_epi32(_mm_cvtsi64_si128(form as i64)));
            let unused = _mm256_sub_epi32(_mm256_set1_epi32(32), bits);
            [
                numbers(_mm256_shuffle_ps::<FIRST_TWO>(ab, cd), unused),
                numbers(_mm256_shuffle_ps::<LAST_TWO>(ab, cd), unused),
                numbers(_mm256_shuffle_ps::<FIRST_TWO>(ab_high, cd_high), unused),
            ]
        }
    }
}
