//! SSE2, which every x86-64 processor has. Rust asks for `unsafe` wherever a processor's feature is used.
#![allow(unsafe_code)]

use std::arch::x86_64::*;

type Floats = [f32; 4];

#[inline(always)]
fn load(floats: Floats) -> __m128 {
    // SAFETY: the array has the four floats, which can lie anywhere, and x86-64 has SSE2.
    unsafe { _mm_loadu_ps(floats.as_ptr()) }
}

#[inline(always)]
pub fn store(v: __m128) -> Floats {
    let mut floats = Floats::default();
    // SAFETY: the array has room for the four floats, which can lie anywhere, and x86-64 has SSE2.
    unsafe { _mm_storeu_ps(floats.as_mut_ptr(), v) };
    floats
}

macro_rules! binary {
    ($($name:ident $intrinsic:ident),*) => {$(
        #[inline(always)]
        pub fn $name(a: Floats, b: Floats) -> Floats {
            // SAFETY: x86-64 has SSE2.
            unsafe { store($intrinsic(load(a), load(b))) }
        }
    )*};
}
binary!(add _mm_add_ps, sub _mm_sub_ps, mul _mm_mul_ps, div _mm_div_ps, and _mm_and_ps, xor _mm_xor_ps, equal _mm_cmpeq_ps);

/// The bits of `a` that `b` does not have.
#[inline(always)]
pub fn and_not(a: Floats, b: Floats) -> Floats {
    // SAFETY: x86-64 has SSE2.
    unsafe { store(_mm_andnot_ps(load(b), load(a))) }
}

#[inline(always)]
pub fn sqrt(a: Floats) -> Floats {
    // SAFETY: x86-64 has SSE2.
    unsafe { store(_mm_sqrt_ps(load(a))) }
}

#[inline(always)]
fn widen(bytes: [u8; 4]) -> __m128i {
    // SAFETY: x86-64 has SSE2.
    unsafe {
        let none = _mm_setzero_si128();
        _mm_unpacklo_epi16(_mm_unpacklo_epi8(_mm_cvtsi32_si128(i32::from_le_bytes(bytes)), none), none)
    }
}

#[inline(always)]
pub fn from_bytes(bytes: [u8; 4]) -> Floats {
    // SAFETY: x86-64 has SSE2.
    unsafe { store(_mm_cvtepi32_ps(widen(bytes))) }
}

#[inline(always)]
pub fn from_ints([a, b, c, d]: [i32; 4]) -> Floats {
    // SAFETY: x86-64 has SSE2.
    unsafe { store(_mm_cvtepi32_ps(_mm_setr_epi32(a, b, c, d))) }
}

#[inline(always)]
pub fn transposed([x, y, z, w]: [Floats; 4]) -> [Floats; 4] {
    // SAFETY: x86-64 has SSE2.
    unsafe {
        let (x, y, z, w) = (load(x), load(y), load(z), load(w));
        let (xy, zw) = (_mm_unpacklo_ps(x, y), _mm_unpacklo_ps(z, w));
        let (xy_high, zw_high) = (_mm_unpackhi_ps(x, y), _mm_unpackhi_ps(z, w));
        [
            store(_mm_movelh_ps(xy, zw)),
            store(_mm_movehl_ps(zw, xy)),
            store(_mm_movelh_ps(xy_high, zw_high)),
            store(_mm_movehl_ps(zw_high, xy_high)),
        ]
    }
}

/// The parts of [`super::Places`], with two to the power of each one's bits in place of its scale. Whole floats have no
/// bits here.
#[inline(always)]
pub fn places(at: u32, components: u32, bits: [u8; 4], raw_mark: u8) -> ([u32; 4], u32, u8, Floats) {
    // SAFETY: x86-64 has SSE2, and the array has room for the four numbers.
    unsafe {
        let bits = widen(bits);
        let raw = _mm_cmpeq_epi32(bits, _mm_set1_epi32(i32::from(raw_mark)));
        let packed = _mm_andnot_si128(raw, bits);
        // The exponent of a float is offset by 127, and is above the 23 bits that follow the point.
        let powers = _mm_slli_epi32::<23>(_mm_add_epi32(packed, _mm_set1_epi32(127)));
        let of_one = _mm_or_si128(packed, _mm_and_si128(raw, _mm_set1_epi32(32)));
        // Both factors fit 16 bits.
        let sizes = _mm_madd_epi16(of_one, _mm_set1_epi32(components as i32));
        // Each size, and those of all before it.
        let pairs = _mm_add_epi32(sizes, _mm_slli_si128::<4>(sizes));
        let sums = _mm_add_epi32(pairs, _mm_slli_si128::<8>(pairs));
        let mut first = [0; 4];
        _mm_storeu_si128(first.as_mut_ptr().cast(), _mm_add_epi32(_mm_set1_epi32(at as i32), _mm_slli_si128::<4>(sums)));
        let end = at.wrapping_add(_mm_cvtsi128_si32(_mm_shuffle_epi32::<0b11>(sums)) as u32);
        (first, end, _mm_movemask_ps(_mm_castsi128_ps(raw)) as u8, store(_mm_castsi128_ps(powers)))
    }
}
