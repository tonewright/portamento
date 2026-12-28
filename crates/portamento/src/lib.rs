// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decodes animations compressed with the Animation Compression Library (ACL).
//!
//! A clip is a buffer of [`Transforms`] or [`Floats`]. Read one, take a player from it, and ask that for the pose at a time.
//! A clip whose samples were split off also needs its [`Database`].

mod bits;
mod bytes;
mod database;
mod error;
pub mod floats;
mod header;
mod lanes;
mod packed;
mod timeline;
pub mod transforms;

pub use database::{Bulk, Database};
pub use error::Error;
pub use header::{Header, Kind, Version};
pub use floats::Floats;
pub use transforms::{Transform, Transforms};

#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct Readme;
