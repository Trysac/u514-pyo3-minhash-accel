// The README is the crate documentation, so its usage example runs as a doc test.
#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

pub mod dedup;
mod error;
pub mod lsh;
pub mod minhash;
pub mod python;
pub mod shingles;
pub mod simhash;

pub use error::DedupError;
