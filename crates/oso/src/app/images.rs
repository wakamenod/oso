//! Pictures in image-mode (ADR 0231): what each tiled window that shows an image-mode buffer
//! draws. On Unix and Windows (ADR 0251), `host` drives the view helper through its client,
//! `view` is one window's view, `transform` how it shows its picture, `animation` each buffer's
//! animation, `cache` the decoded pixels kept and `prefetch` an animation's frames decoded
//! ahead, `beside` the viewer's next and previous pictures (ADR 0325), and `pages` one window's
//! view of a PDF in pdf-view-mode (step 5); elsewhere `none`
//! says that pictures and PDFs are not shown there. On every system, `files` finds the picture
//! `n` and `p` visit, and `viewer` opens a PDF in the system's viewer (ADR 0249).
//!
//! Must not depend on: a decoder, or anything that blocks the UI thread.

#[cfg(any(unix, windows))]
mod animation;
#[cfg(any(unix, windows))]
mod beside;
#[cfg(any(unix, windows))]
mod cache;
mod files;
#[cfg(any(unix, windows))]
mod host;
#[cfg(not(any(unix, windows)))]
mod none;
#[cfg(any(unix, windows))]
mod pages;
#[cfg(any(unix, windows))]
mod prefetch;
#[cfg(any(unix, windows))]
mod transform;
#[cfg(any(unix, windows))]
mod view;
mod viewer;

pub(super) use files::Found as PictureFound;
#[cfg(any(unix, windows))]
pub(super) use host::{Images, NotAsked};
// For a device's stills (ADR 0357).
#[cfg(target_os = "macos")]
pub(super) use host::whole;
#[cfg(not(any(unix, windows)))]
pub(super) use none::{Images, NotAsked};
#[cfg(target_os = "macos")]
pub(super) use view::{REFIT_AFTER, why as refused_line};
