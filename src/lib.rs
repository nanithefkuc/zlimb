//! Fixed-width unsigned (`Uint<L>`) and two's-complement signed (`Sint<L>`)
//! multi-limb integers over uniform little-endian `[u64; L]` storage.
//!
//! # Design contracts
//!
//! - **Uniform storage, no cap:** `Uint<L>` and `Sint<L>` store `[u64; L]` in
//!   little-endian limb order (limb `0` is least significant) for every `L >= 2`,
//!   with no internal upper cap and no power-of-two restriction. Width sets are
//!   consumer policy.
//! - **Checked exact arithmetic, no operators:** Neither [`Uint`] nor [`Sint`]
//!   implements `core::ops` arithmetic or bitwise operator traits. Fallible
//!   operations return `Option`, returning `None` on overflow, underflow,
//!   division by zero, `Sint::MIN / -1`, or inexact division.
//! - **Portable `no_std`, zero dependencies, safe:** The crate builds with
//!   `#![no_std]`, zero runtime dependencies, zero heap allocations, and
//!   `#![forbid(unsafe_code)]` on Rust 1.89+ (Edition 2024).
//! - **Variable-time:** Operations are variable-time and make no constant-time
//!   guarantee. Do not use this crate for secret or cryptographic data.

#![no_std]
#![forbid(unsafe_code)]

mod div;
mod fmt;
pub mod limb;
mod sint;
mod uint;

#[cfg(feature = "internals")]
pub mod internals;

pub use sint::Sint;
pub use uint::Uint;
