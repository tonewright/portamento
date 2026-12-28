//! Four floats at a time: SSE2 on x86-64, and plain arithmetic elsewhere. Where a processor has AVX2, a [`Work`] is
//! compiled for it as well, and unpacks a track's components together.
//!
//! All of them give the same bits.

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(any(test, not(target_arch = "x86_64")))]
mod portable;
#[cfg(target_arch = "x86_64")]
mod sse2;

#[cfg(not(target_arch = "x86_64"))]
use portable as arch;
#[cfg(target_arch = "x86_64")]
use sse2 as arch;

use crate::bits;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C, align(16))]
pub(crate) struct Lanes(pub [f32; 4]);

/// A loop worth compiling once for each kind of processor.
pub(crate) trait Work {
    /// Marked `#[inline(always)]`, so it takes on what the processor offers.
    fn run<U: Unpack>(self);
}

/// How one kind of processor takes packed components out of a stream.
pub(crate) trait Unpack {
    /// The three components of four tracks: each track's first bit, and its bits a component.
    fn three(stream: &[u8], first: [usize; 4], bits: [u8; 4]) -> [Lanes; 3];
}

/// Unpacks with plain integers.
struct Plain;

impl Unpack for Plain {
    #[inline(always)]
    fn three(stream: &[u8], first: [usize; 4], bits: [u8; 4]) -> [Lanes; 3] {
        let [a, b, c, d]: [[i32; 3]; 4] = std::array::from_fn(|n| bits::packed(stream, first[n], u32::from(bits[n])));
        std::array::from_fn(|n| Lanes::from_ints([a[n], b[n], c[n], d[n]]))
    }
}

/// Do `work` with the best this processor has.
#[inline]
pub(crate) fn best(work: impl Work) {
    #[cfg(target_arch = "x86_64")]
    if avx2::is_here() {
        return avx2::run(work);
    }
    work.run::<Plain>();
}

macro_rules! operators {
    ($($trait:ident $method:ident),*) => {$(
        impl std::ops::$trait for Lanes {
            type Output = Self;
            #[inline(always)]
            fn $method(self, other: Self) -> Self {
                Self(arch::$method(self.0, other.0))
            }
        }
    )*};
}
operators!(Add add, Sub sub, Mul mul, Div div);

impl Lanes {
    #[inline(always)]
    pub fn splat(value: f32) -> Self {
        Self([value; 4])
    }

    /// Four floats as a file stores them.
    #[inline(always)]
    pub fn from_file(bytes: &[u8; 16]) -> Self {
        Self(std::array::from_fn(|n| f32::from_le_bytes([bytes[n * 4], bytes[n * 4 + 1], bytes[n * 4 + 2], bytes[n * 4 + 3]])))
    }

    #[inline(always)]
    pub fn from_bytes(bytes: [u8; 4]) -> Self {
        Self::from_ints(bytes.map(i32::from))
    }

    #[inline(always)]
    pub fn from_ints(ints: [i32; 4]) -> Self {
        Self(arch::from_ints(ints))
    }

    #[inline(always)]
    pub fn abs(self) -> Self {
        Self(arch::and_not(self.0, [-0.0; 4]))
    }

    /// All the bits of each lane that is zero, and none of the others'.
    #[inline(always)]
    pub fn is_zero(self) -> Self {
        Self(arch::equal(self.0, [0.0; 4]))
    }

    /// `other` in the lanes `mask` has all the bits of.
    #[inline(always)]
    pub fn or_where(self, mask: Self, other: Self) -> Self {
        Self(arch::xor(arch::and_not(self.0, mask.0), arch::and(other.0, mask.0)))
    }

    #[inline(always)]
    pub fn sqrt(self) -> Self {
        Self(arch::sqrt(self.0))
    }

    /// Each lane negated where the same lane of `sign` has its sign bit set.
    #[inline(always)]
    pub fn flipped_by(self, sign: Self) -> Self {
        Self(arch::xor(self.0, arch::and(sign.0, [-0.0; 4])))
    }

    /// `self` at 0 and `other` at 1.
    #[inline(always)]
    pub fn lerp(self, other: Self, alpha: Self) -> Self {
        other * alpha + (self - self * alpha)
    }

    /// Four vectors of `x`, `y`, `z`, `w` from one of each, or the other way around.
    #[inline(always)]
    pub fn transposed([x, y, z, w]: [Self; 4]) -> [[f32; 4]; 4] {
        arch::transposed([x.0, y.0, z.0, w.0])
    }
}
