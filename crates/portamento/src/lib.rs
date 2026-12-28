//! Animations compressed with the Animation Compression Library (ACL), decoded.
#![forbid(unsafe_code)]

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
