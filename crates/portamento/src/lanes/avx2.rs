//! What AVX2 does better: a shift of its own for each component, and any bytes to any place.
#![allow(unsafe_code)]

use super::sse2::store;
use super::{Lanes, Unpack, Work};
use crate::bits::{tail, MOST};
use std::arch::x86_64::*;

#[inline]
pub fn is_here() -> bool {
    is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi2")
}

/// Do `work` with AVX2, on a processor where [`is_here`].
#[inline]
pub fn run(work: impl Work) {
    #[target_feature(enable = "avx2,bmi2")]
    fn with_it(work: impl Work) {
        work.run::<Avx2>();
    }
    assert!(is_here());
    // SAFETY: the processor has both features.
    unsafe { with_it(work) }
}

/// Only [`run`] hands it out, so its methods run where AVX2 is.
pub struct Avx2;

/// How to take three components out of 16 bytes.
#[derive(Clone, Copy)]
#[repr(C, align(32))]
struct Moves {
    /// The four bytes each component begins in, the last one first, which makes them little-endian.
    bytes: [u8; 16],
    /// The bits before it in the first of them.
    before: [u32; 4],
}

/// One for each number of bits a component, times eight, and the bits before the first one in its byte.
static MOVES: [Moves; 256] = {
    let mut all = [Moves { bytes: [0x80; 16], before: [0; 4] }; 256];
    let mut n = 0;
    while n <= MOST as usize * 8 + 7 {
        let mut c = 0;
        while c < 3 {
            let bit = n % 8 + c * (n / 8);
            all[n].before[c] = (bit % 8) as u32;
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

impl Unpack for Avx2 {
    // The functions here say `always`, as one that is called instead passes everything through memory.
    #[inline(always)]
    fn three(stream: &[u8], first: [usize; 4], bits: [u8; 4]) -> [Lanes; 3] {
        // SAFETY: only `run` names this type, so the processor has AVX2.
        unsafe {
            // Each component in the high bits of a lane of its own.
            let track = |n: usize| {
                let moves = &MOVES[usize::from(bits[n] % 32) * 8 + first[n] % 8];
                let bytes = _mm_shuffle_epi8(sixteen(stream, first[n] / 8), load(&moves.bytes));
                _mm_castsi128_ps(_mm_sllv_epi32(bytes, load_words(&moves.before)))
            };
            let (a, b, c, d) = (track(0), track(1), track(2), track(3));
            let (ab, cd) = (_mm_unpacklo_ps(a, b), _mm_unpacklo_ps(c, d));
            let (ab_high, cd_high) = (_mm_unpackhi_ps(a, b), _mm_unpackhi_ps(c, d));
            // A shift by all 32 bits leaves nothing, as it should where there are none.
            let after = _mm_sub_epi32(_mm_set1_epi32(32), _mm_cvtepu8_epi32(_mm_cvtsi32_si128(i32::from_le_bytes(bits))));
            [_mm_movelh_ps(ab, cd), _mm_movehl_ps(cd, ab), _mm_movelh_ps(ab_high, cd_high)]
                .map(|v| Lanes(store(_mm_cvtepi32_ps(_mm_srlv_epi32(_mm_castps_si128(v), after)))))
        }
    }
}

#[inline(always)]
fn load(bytes: &[u8; 16]) -> __m128i {
    // SAFETY: the reference is to 16 bytes, which can lie anywhere, and x86-64 has SSE2.
    unsafe { _mm_loadu_si128(bytes.as_ptr().cast()) }
}

#[inline(always)]
fn load_words(words: &[u32; 4]) -> __m128i {
    // SAFETY: the reference is to 16 bytes, which can lie anywhere, and x86-64 has SSE2.
    unsafe { _mm_loadu_si128(words.as_ptr().cast()) }
}

/// The stream's 16 bytes from `at` on, with zeros past its end.
#[inline(always)]
fn sixteen(stream: &[u8], at: usize) -> __m128i {
    match stream.get(at..).and_then(|rest| rest.first_chunk()) {
        Some(bytes) => load(bytes),
        None => load(&tail(stream, at)),
    }
}
