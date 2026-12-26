//! The view helper (ADR 0231): the process that decodes pictures and PDFs for oso, so that a crafted
//! file's bytes never reach a decoder in oso's own process, which holds every buffer.
//!
//! Must not depend on: `oso` or `oso-browser-helper`; it reads bytes and writes pixels, and has
//! no window.
//!
//! - It takes its channel first, and stops if that is not one (exit 2): on Unix its end at
//!   descriptor 3, a socket its own user holds; on Windows its standard input and output,
//!   pipes oso made (ADR 0251).
//! - Its argument gives its role: pictures, or with `pdf`, PDFs (step 5), each in a sandbox of
//!   its own.
//! - It loads what its decoders need from files, then enters the sandbox, and stops if it
//!   cannot (exit 3): nothing is decoded outside it, on any system (ADR 0231, step 3). On
//!   Windows oso starts it in the sandbox, and entering checks that it is there.
//! - It then answers one request at a time until oso closes the channel.
//! - It has no `unsafe` of its own: what touches the system is `oso-platform`'s, and taking a
//!   handle oso sent is `oso-view`'s channel's.

#![deny(unsafe_code)]

#[cfg(any(unix, windows))]
mod animation;
#[cfg(any(unix, windows))]
mod decode;
#[cfg(any(unix, windows))]
mod file;
#[cfg(target_os = "macos")]
mod pdf;
#[cfg(any(unix, windows))]
mod picture;
#[cfg(any(unix, windows))]
mod profile;
#[cfg(any(unix, windows))]
mod raster;
#[cfg(any(unix, windows))]
mod serve;
#[cfg(any(unix, windows))]
mod sniff;
#[cfg(target_os = "macos")]
mod system;
#[cfg(any(unix, windows))]
mod vector;

use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(any(unix, windows))]
    {
        serve::run()
    }
    #[cfg(not(any(unix, windows)))]
    {
        // No channel and no sandbox here (ADR 0231, step 9): as `serve`'s `NO_SANDBOX`.
        ExitCode::from(3)
    }
}
