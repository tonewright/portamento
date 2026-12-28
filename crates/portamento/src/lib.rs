// SPDX-FileCopyrightText: 2026 stringwright
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decodes animations compressed with the Animation Compression Library (ACL).
//!
//! A clip is a buffer of [`Transforms`] or [`Floats`]. Read one, and ask a player for its pose at a time:
//!
//! ```no_run
//! use portamento::{Transform, TransformPlayer, Transforms};
//!
//! # fn pose(bytes: &[u8]) -> Result<Vec<Transform>, portamento::Error> {
//! let clip = Transforms::read(bytes, None)?;
//! let mut pose = vec![Transform::default(); clip.tracks()];
//! TransformPlayer::new().pose(&clip, 0.5, &mut pose);
//! # Ok(pose)
//! # }
//! ```
//!
//! A clip whose samples were split off also needs its [`Database`]. Clips can be shared between threads; give each thread a
//! player of its own.

// A clip's bits are counted in `usize`, and four billion bits are half a gigabyte.
#[cfg(not(target_pointer_width = "64"))]
compile_error!("Portamento needs a 64-bit system");

mod bits;
mod bytes;
mod database;
mod error;
mod floats;
mod header;
mod kept;
mod lanes;
mod motion;
mod packed;
mod timeline;
mod transforms;
mod version;

pub use bytes::is_intact;
pub use database::{Bulk, Database, DatabaseHeader};
pub use error::Error;
pub use floats::{FloatMemory, FloatPlayer, Floats};
pub use header::Header;
pub use transforms::{Transform, TransformMemory, TransformPlayer, Transforms};
pub use version::{Kind, Version};

const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<(Transforms, TransformMemory, TransformPlayer, Floats, FloatMemory, FloatPlayer, Database)>();
};

#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct Readme;
