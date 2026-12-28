//! SSE2, which every x86-64 processor has. Rust asks for `unsafe` wherever a processor's feature is used.
#![allow(unsafe_code)]

use std::arch::x86_64::*;

type Floats = [f32; 4];

#[inline]
#[target_feature(enable = "sse2")]
fn load(floats: Floats) -> __m128 {
    // SAFETY: the array has the four floats, and they can lie anywhere.
    unsafe { _mm_loadu_ps(floats.as_ptr()) }
}

#[inline]
#[target_feature(enable = "sse2")]
pub fn store(v: __m128) -> Floats {
    let mut floats = Floats::default();
    // SAFETY: the array has room for the four floats, and they can lie anywhere.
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
