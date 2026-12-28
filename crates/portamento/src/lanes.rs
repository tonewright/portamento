//! Four floats at a time. Written over arrays, which the compiler turns into the target's vector instructions.

use std::ops::{Add, Div, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C, align(16))]
pub(crate) struct Lanes(pub [f32; 4]);

macro_rules! each {
    ($trait:ident, $method:ident, $op:tt) => {
        impl $trait for Lanes {
            type Output = Self;
            #[inline(always)]
            fn $method(self, other: Self) -> Self {
                let (a, b) = (self.0, other.0);
                Self([a[0] $op b[0], a[1] $op b[1], a[2] $op b[2], a[3] $op b[3]])
            }
        }
    };
}
each!(Add, add, +);
each!(Sub, sub, -);
each!(Mul, mul, *);
each!(Div, div, /);

impl Lanes {
    #[inline(always)]
    pub fn splat(value: f32) -> Self {
        Self([value; 4])
    }

    #[inline(always)]
    pub fn from_ints(ints: [i32; 4]) -> Self {
        Self(ints.map(|n| n as f32))
    }

    #[inline(always)]
    pub fn abs(self) -> Self {
        Self(self.0.map(f32::abs))
    }

    #[inline(always)]
    pub fn sqrt(self) -> Self {
        Self(self.0.map(f32::sqrt))
    }

    /// Each lane negated where the same lane of `sign` has its sign bit set.
    #[inline(always)]
    pub fn flipped_by(self, sign: Self) -> Self {
        Self(std::array::from_fn(|n| f32::from_bits(self.0[n].to_bits() ^ (sign.0[n].to_bits() & (1 << 31)))))
    }

    /// `self` at 0 and `other` at 1.
    #[inline(always)]
    pub fn lerp(self, other: Self, alpha: Self) -> Self {
        other * alpha + (self - self * alpha)
    }

    /// Four vectors of `x`, `y`, `z`, `w` from one of each.
    #[inline(always)]
    pub fn transposed([x, y, z, w]: [Self; 4]) -> [[f32; 4]; 4] {
        std::array::from_fn(|n| [x.0[n], y.0[n], z.0[n], w.0[n]])
    }
}
