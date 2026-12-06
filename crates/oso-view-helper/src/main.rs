//! The view helper (ADR 0231): the process that decodes pictures and PDFs for oso, so that a crafted
//! file's bytes never reach a decoder in oso's own process, which holds every buffer.
//!
//! Must not depend on: `oso` or `oso-browser-helper`; it reads bytes and writes pixels, and has
//! no window.
//!
//! - It takes its end of the channel at descriptor 3 first, and stops if that is not a socket
//!   its own user holds (exit 2).
//! - Its argument gives its role: pictures, or with `pdf`, PDFs (step 5), each in a sandbox of
//!   its own.
//! - It loads what its decoders need from files, then enters the sandbox, and stops if it
//!   cannot (exit 3): nothing is decoded outside it, on any system (ADR 0231, step 3).
//! - It then answers one request at a time until oso closes the channel.

#[cfg(unix)]
mod animation;
#[cfg(unix)]
mod decode;
#[cfg(unix)]
mod file;
#[cfg(all(unix, target_os = "macos"))]
mod pdf;
#[cfg(unix)]
mod picture;
#[cfg(unix)]
mod raster;
#[cfg(unix)]
mod serve;
#[cfg(unix)]
mod sniff;
#[cfg(all(unix, target_os = "macos"))]
mod system;
#[cfg(unix)]
mod vector;

use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(unix)]
    {
        serve::run()
    }
    #[cfg(not(unix))]
    {
        // No channel and no sandbox here yet (ADR 0231, step 9): as `serve`'s `NO_SANDBOX`.
        ExitCode::from(3)
    }
}
