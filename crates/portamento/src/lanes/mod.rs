// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Eight floats at a time, on whatever the processor has: [`Processor`] says what each kind does its own way, and [`best`]
//! picks one at run time. All of them give the same bits.

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(any(test, not(target_arch = "x86_64")))]
mod portable;
#[cfg(target_arch = "x86_64")]
mod sse2;
#[cfg(test)]
mod tests;

#[cfg(target_arch = "x86_64")]
use avx2::Avx2;
#[cfg(not(target_arch = "x86_64"))]
pub(crate) use portable::Portable as Baseline;
#[cfg(target_arch = "x86_64")]
pub(crate) use sse2::Sse2 as Baseline;

use std::marker::PhantomData;
use std::ops::{Add, Div, Mul, Sub};

/// How many floats go together.
pub(crate) const WIDTH: usize = 8;

/// Eight floats in memory.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C, align(32))]
pub(crate) struct Eight(pub [f32; WIDTH]);

/// What one kind of processor does its own way. The methods are all `#[inline(always)]`, so that they take on what the
/// function they are used in may use.
pub(crate) trait Processor: Copy {
    fn add(a: Eight, b: Eight) -> Eight;
    fn sub(a: Eight, b: Eight) -> Eight;
    fn mul(a: Eight, b: Eight) -> Eight;
    fn div(a: Eight, b: Eight) -> Eight;
    fn sqrt(a: Eight) -> Eight;

    fn and(a: Eight, b: Eight) -> Eight;
    fn xor(a: Eight, b: Eight) -> Eight;
    /// The bits of `a` that `b` does not have.
    fn and_not(a: Eight, b: Eight) -> Eight;
    /// All the bits of each lane that is equal.
    fn equal(a: Eight, b: Eight) -> Eight;

    fn from_bytes(bytes: [u8; WIDTH]) -> Eight;

    /// Eight vectors from the `x`, `y`, `z` and `w` of each.
    fn transposed(components: [Eight; 4]) -> [[f32; 4]; WIDTH];

    /// How eight values are packed, one after another from bit `at` on, each in so many `bits` a component. `raw_mark` bits
    /// mean whole floats.
    fn places(at: u32, components: u32, bits: [u8; WIDTH], raw_mark: u8) -> Places;

    /// One packed component of eight tracks, by each one's first bit in the stream and its number of bits.
    fn one(stream: &[u8], first: [usize; WIDTH], bits: [u8; WIDTH]) -> Eight;

    /// Three packed components of eight tracks.
    fn three(stream: &[u8], first: [usize; WIDTH], bits: [u8; WIDTH]) -> [Eight; 3];
}

/// Where packed values are in a sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Places {
    /// The first bit of each.
    pub at: [u32; WIDTH],
    /// The first bit after them.
    pub end: u32,
    /// The bits of each one's components: none for whole floats, and none for a number no version packs with, which only a
    /// damaged file has.
    pub bits: [u8; WIDTH],
    /// A bit for each that is whole floats.
    pub raw: u8,
    /// Two to the power of those bits.
    pub powers: Eight,
}

/// A loop worth compiling once for each kind of processor. Its method is `#[inline(always)]` too.
pub(crate) trait Work {
    fn run<P: Processor>(self);
}

/// Do `work` with the best this processor has.
#[inline]
pub(crate) fn best(work: impl Work) {
    #[cfg(target_arch = "x86_64")]
    if Avx2::is_here() {
        return Avx2::run(work);
    }
    work.run::<Baseline>();
}

/// Eight floats in a processor's hands.
#[derive(Clone, Copy)]
pub(crate) struct Lanes<P>(pub Eight, PhantomData<P>);

macro_rules! operators {
    ($($trait:ident $method:ident),*) => {$(
        impl<P: Processor> $trait for Lanes<P> {
            type Output = Self;
            #[inline(always)]
            fn $method(self, other: Self) -> Self {
                Self::of(P::$method(self.0, other.0))
            }
        }
    )*};
}
operators!(Add add, Sub sub, Mul mul, Div div);

impl<P: Processor> Lanes<P> {
    #[inline(always)]
    pub fn of(eight: Eight) -> Self {
        Self(eight, PhantomData)
    }

    #[inline(always)]
    pub fn splat(value: f32) -> Self {
        Self::of(Eight([value; WIDTH]))
    }

    #[inline(always)]
    pub fn from_bytes(bytes: [u8; WIDTH]) -> Self {
        Self::of(P::from_bytes(bytes))
    }

    #[inline(always)]
    pub fn abs(self) -> Self {
        Self::of(P::and_not(self.0, Eight([-0.0; WIDTH])))
    }

    #[inline(always)]
    pub fn sqrt(self) -> Self {
        Self::of(P::sqrt(self.0))
    }

    /// Each lane negated where the same lane of `sign` has its sign bit set.
    #[inline(always)]
    pub fn flipped_by(self, sign: Self) -> Self {
        Self::of(P::xor(self.0, P::and(sign.0, Eight([-0.0; WIDTH]))))
    }

    /// All the bits of each lane that is zero, and none of the others'.
    #[inline(always)]
    pub fn is_zero(self) -> Self {
        Self::of(P::equal(self.0, Eight::default()))
    }

    /// `other` in the lanes `mask` has all the bits of.
    #[inline(always)]
    pub fn or_where(self, mask: Self, other: Self) -> Self {
        Self::of(P::xor(P::and_not(self.0, mask.0), P::and(other.0, mask.0)))
    }

    /// What [`lerp`](Self::lerp) gives at 0, which leaves no zero negative.
    #[inline(always)]
    pub fn unblended(self) -> Self {
        self + Self::splat(0.0)
    }

    /// `self` at 0 and `other` at 1.
    #[inline(always)]
    pub fn lerp(self, other: Self, alpha: Self) -> Self {
        other * alpha + (self - self * alpha)
    }
}
