//! One animation kept between requests (ADR 0231, step 4c): the file's bytes, its decoder after
//! the last frame it gave, and that frame, so that playing it decodes each frame once rather
//! than every frame before it again, and a second view's request for the same frame decodes
//! nothing.
//!
//! Must not depend on: `serve`; the helper's loop holds it, so a new helper starts with none.
//!
//! - It is the file's only while the file is the same on disk: its device, inode, length and
//!   modification time ([`Identity`]).
//! - It holds no more than one request does: the bytes, within the file limit; the decoder,
//!   within its memory limit; and one frame, of a picture whose frames were counted within the
//!   animation limits when its header was read.
//! - A frame before the last one given starts the decoder again from the bytes.

use std::io::Cursor;
use std::sync::Arc;

use image::{Frames, RgbaImage};
use oso_view::message::Format;

use crate::file::Identity;
use crate::picture::{Header, Problem};
use crate::raster;

/// An animation's file, and where its decoder stands.
pub(crate) struct Animation {
    identity: Identity,
    format: Format,
    pub(crate) header: Header,
    bytes: Arc<[u8]>,
    frames: Frames<'static>,
    /// The index the decoder gives next.
    next: u32,
    /// The frame it gave last: its index, its pixels at its own size, and its delay.
    last: Option<(u32, RgbaImage, u32)>,
    /// How many frames the decoder has given, for the tests.
    #[cfg(test)]
    pub(crate) decoded: u32,
}

impl Animation {
    /// The animation in `bytes`, which hold `format` with `header`, for the file `identity`
    /// names; `None` if they hold no animation.
    pub(crate) fn new(
        identity: Identity,
        format: Format,
        header: Header,
        bytes: Vec<u8>,
    ) -> Option<Self> {
        let bytes: Arc<[u8]> = bytes.into();
        let frames = raster::animation(Cursor::new(Arc::clone(&bytes)), format)?;
        Some(Self {
            identity,
            format,
            header,
            bytes,
            frames,
            next: 0,
            last: None,
            #[cfg(test)]
            decoded: 0,
        })
    }

    /// Whether it is the animation of the file `identity` names.
    pub(crate) fn is_of(&self, identity: Option<Identity>) -> bool {
        identity == Some(self.identity)
    }

    /// Frame `index` at its own size, with its delay in milliseconds.
    pub(crate) fn frame(&mut self, index: u32) -> Result<(&RgbaImage, u32), Problem> {
        if index >= self.header.frames {
            return Err(Problem::NoFrame);
        }
        if !matches!(self.last, Some((last, ..)) if last == index) {
            if index < self.next {
                let reader = Cursor::new(Arc::clone(&self.bytes));
                self.frames = raster::animation(reader, self.format).ok_or(Problem::Broken)?;
                self.next = 0;
            }
            // Only the frame asked for is kept: each before it is dropped as it is passed.
            self.last = None;
            while self.next <= index {
                let frame = self.frames.next().ok_or(Problem::NoFrame)?;
                let frame = frame.map_err(raster::problem)?;
                #[cfg(test)]
                {
                    self.decoded += 1;
                }
                if self.next == index {
                    let delay = raster::delay_ms(&frame);
                    self.last = Some((index, frame.into_buffer(), delay));
                }
                self.next += 1;
            }
        }
        match &self.last {
            Some((_, image, delay)) => Ok((image, *delay)),
            None => Err(Problem::NoFrame),
        }
    }
}
