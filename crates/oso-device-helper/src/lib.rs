//! The device helper (ADR 0357, step 2), but for its `main`: a library, so that its tests can be the
//! helper of oso's real client, on any Unix and with no framework of Apple's.
//!
//! Must not depend on: the app.
//!
//! - `simulator`: a simulator's screen and its input, through a private framework. All of the crate's `unsafe`
//!   is there, and it is built only with the feature `helper`, on macOS.
//! - `serve`: the helper's life, over any screen that gives its pictures.
//! - `turn`: a turned device's picture, set right as it is copied.

#![deny(unsafe_code)]

#[cfg(unix)]
pub mod serve;
#[cfg(all(target_os = "macos", feature = "helper"))]
#[allow(unsafe_code, reason = "calls Objective-C (ADR 0357)")]
pub mod simulator;
pub mod turn;
