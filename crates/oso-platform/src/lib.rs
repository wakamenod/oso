//! OS abstractions (ADR 0003, ADR 0004): the text system backends, the window layer's
//! events (ADR 0070), what keeps text private to its user, what decides who may reach a
//! file beyond its mode, the control sockets' transport (ADR 0085), process spawning
//! and pseudo-terminals (ADR 0120), asking for the person's attention for agent sessions,
//! random bytes from the system (ADR 0121), the machine's name (ADR 0141), and the CPU time
//! a thread has run, for the syntax worker's limits (ADR 0172), and the sound for what waits, with
//! whether anybody may be there to hear it (ADR 0358). With the `browser` feature, on
//! macOS, loading a library by its path and checking that code is signed as this app is, for
//! CEF's framework, and decoding a web page's snapshot (ADR 0206); and reading a generic password
//! from the person's keychain, for a dist's token (ADR 0212). For the view helper (ADR 0231),
//! memory shared with a child, and shutting a process into the system's sandbox, or on Windows
//! starting it in one, with its pipes (`helper_pipe`, ADR 0251); with
//! the `view-decoders` feature, on macOS, the helper's ImageIO decoders, and drawing PDFs and
//! reading their outline and labels (step 5).
//!
//! Must not depend on: any workspace crate (`oso-core`, `oso-render`, `oso`),
//! wgpu or winit.
//!
//! `clipboard` reads and writes the OS clipboard off the UI thread (ADR 0074). IME
//! and filesystem arrive later. `oso_platform::process` is
//! the only place allowed to spawn child processes (ADR 0010).

pub mod clipboard;
pub mod control;
pub mod file_meta;
#[cfg(windows)]
pub mod helper_pipe;
pub mod host;
#[cfg(all(feature = "browser", target_os = "macos"))]
pub mod image;
#[cfg(all(feature = "view-decoders", target_os = "macos"))]
pub mod image_io;
#[cfg(all(feature = "browser", target_os = "macos"))]
pub mod keychain;
#[cfg(all(feature = "library", target_os = "macos"))]
pub mod library;
pub mod notify;
#[cfg(all(feature = "view-decoders", target_os = "macos"))]
pub mod pdf;
pub mod privacy;
pub mod process;
pub mod random;
pub mod sandbox;
#[cfg(any(unix, windows))]
pub mod shared_map;
#[cfg(target_os = "macos")]
pub mod signature;
pub mod sound;
pub mod text;
pub mod thread_time;
pub mod window;
