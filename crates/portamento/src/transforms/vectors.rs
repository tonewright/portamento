// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Eight vectors or rotations at a time, a component in each [`Eight`].

use crate::lanes::{Eight, Lanes, Processor};

/// The `x`, `y`, `z` and `w` of eight vectors.
pub type Vectors = [Eight; 4];

/// The missing component of unit rotations stored by the other three, which were chosen to leave it positive.
#[inline(always)]
pub fn with_w<P: Processor>([x, y, z]: [Lanes<P>; 3]) -> Vectors {
    let squared = Lanes::splat(1.0) - x * x - y * y - z * z;
    // Rounding can take it below zero.
    [x.0, y.0, z.0, squared.abs().sqrt().0]
}

#[inline(always)]
pub fn dot<P: Processor>(a: [Lanes<P>; 4], b: [Lanes<P>; 4]) -> Lanes<P> {
    a[3] * b[3] + (a[2] * b[2] + (a[1] * b[1] + a[0] * b[0]))
}

#[inline(always)]
pub fn normalized<P: Processor>(vectors: [Lanes<P>; 4]) -> [Lanes<P>; 4] {
    let inverse = Lanes::splat(1.0) / dot(vectors, vectors).sqrt();
    let [x, y, z, w] = vectors;
    [x * inverse, y * inverse, z * inverse, w * inverse]
}

/// Vectors in a processor's hands, and back in memory.
#[inline(always)]
pub fn held<P: Processor>([x, y, z, w]: Vectors) -> [Lanes<P>; 4] {
    [Lanes::of(x), Lanes::of(y), Lanes::of(z), Lanes::of(w)]
}

#[inline(always)]
pub fn stored<P: Processor>([x, y, z, w]: [Lanes<P>; 4]) -> Vectors {
    [x.0, y.0, z.0, w.0]
}
