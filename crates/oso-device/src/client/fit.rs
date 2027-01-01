//! How large oso shows a device's picture (ADR 0380), of which an emulator's helper gives one that fits.
//!
//! Must not depend on: a window, or when oso asks for another size.
//!
//! - The size is read with the writes held, so that of two asked for at once the newer is sent last,
//!   also as a helper says its hello.
//! - The same size again is told too: an emulator gives a picture only as the device draws one, and this asks
//!   for one of how it is now.

use std::sync::PoisonError;

use super::{Live, Shared};
use crate::channel::Channel;
use crate::limits::MAX_SIDE;
use crate::message::Asked;

impl Live {
    /// The picture shows within this many pixels from now on, and with each helper that comes. As with
    /// [`Self::touch`], not for the UI thread.
    pub fn fit(&self, width: u32, height: u32) {
        let size = (width.clamp(1, MAX_SIDE), height.clamp(1, MAX_SIDE));
        self.0.0.seen().fits = Some(size);
        self.0.0.tells_size();
    }
}

impl Shared {
    /// Tells the helper that runs the size asked for last, if there is one and it said its hello.
    pub(super) fn tells_size(&self) {
        let _writes = self.writes.lock().unwrap_or_else(PoisonError::into_inner);
        let (stream, (width, height)) = {
            let seen = self.seen();
            let running = seen.running.as_ref().filter(|_| seen.greeted);
            let stream = running.and_then(|running| running.stream.try_clone().ok());
            let (Some(stream), Some(size)) = (stream, seen.fits) else {
                return;
            };
            (stream, size)
        };
        let Ok(channel) = Channel::new(stream) else {
            return;
        };
        // One that went is told of by what is read of it.
        let _ = channel.ask(Asked::Fit { width, height });
    }
}
