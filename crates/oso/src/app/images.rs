//! Pictures in image-mode (ADR 0231): what each tiled window that shows an image-mode buffer
//! draws. On Unix, `host` drives the view helper through its client, `view` is one window's
//! view, `transform` how it shows its picture and `animation` each buffer's animation; Windows
//! has no client yet, so `none` says that pictures are not shown there. On every system, `files` finds the picture `n` and `p` visit.
//!
//! Must not depend on: a decoder, or anything that blocks the UI thread.

#[cfg(unix)]
mod animation;
mod files;
#[cfg(unix)]
mod host;
#[cfg(not(unix))]
mod none;
#[cfg(unix)]
mod transform;
#[cfg(unix)]
mod view;

pub(super) use files::Found as PictureFound;
#[cfg(unix)]
pub(super) use host::{Images, NotAsked};
#[cfg(not(unix))]
pub(super) use none::{Images, NotAsked};
