//! Pictures in image-mode (ADR 0231): what each tiled window that shows an image-mode buffer
//! draws. On Unix, `host` drives the view helper through its client, `view` is one window's
//! view, `transform` how it shows its picture, `animation` each buffer's animation, `cache` the
//! decoded pixels kept and `prefetch` an animation's frames decoded ahead, and `pages` one
//! window's view of a PDF in pdf-view-mode (step 5); Windows has no client yet, so `none` says
//! that pictures and PDFs are not shown there. On every system, `files` finds the picture `n`
//! and `p` visit, and `viewer` opens a PDF in the system's viewer (ADR 0249).
//!
//! Must not depend on: a decoder, or anything that blocks the UI thread.

#[cfg(unix)]
mod animation;
#[cfg(unix)]
mod cache;
mod files;
#[cfg(unix)]
mod host;
#[cfg(not(unix))]
mod none;
#[cfg(unix)]
mod pages;
#[cfg(unix)]
mod prefetch;
#[cfg(unix)]
mod transform;
#[cfg(unix)]
mod view;
mod viewer;

pub(super) use files::Found as PictureFound;
#[cfg(unix)]
pub(super) use host::{Images, NotAsked};
#[cfg(not(unix))]
pub(super) use none::{Images, NotAsked};
