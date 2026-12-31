//! The device helper (ADR 0357, step 2), but for its `main`: a library, so that its tests can be the
//! helper of oso's real client, on any Unix and with no framework of Apple's.
//!
//! Must not depend on: the app.
//!
//! - `simulator`: a simulator's screen and its input, through a private framework. All of the crate's `unsafe`
//!   is there, and it is built only with the feature `helper`, on macOS.
//! - `elements`: the searches oso asks for, on a thread of their own.
//! - `search`: what can be pressed on a device's screen, over any service that answers.
//! - `emulator`: an Android emulator's screen, through the interface it has for programs, by runs of
//!   curl (ADR 0380). Nothing of Apple's, so it is built and tested on any Unix.
//! - `serve`: the helper's life, over any screen that gives its pictures.
//! - `turn`: a turned device's picture, set right as it is copied.

#![deny(unsafe_code)]

#[cfg(unix)]
mod elements;
#[cfg(unix)]
pub mod emulator;
pub mod search;
#[cfg(unix)]
pub mod serve;
#[cfg(all(target_os = "macos", feature = "helper"))]
#[allow(unsafe_code, reason = "calls Objective-C (ADR 0357)")]
pub mod simulator;
pub mod turn;
