//! What the helper tells oso, one word at a time, and the last one when a thread of its falls.
//!
//! Must not depend on: the screen, or what is told.

use std::sync::{Arc, Mutex};

use oso_device::channel::Channel;
use oso_device::message::{Told, Words};

use super::lock;

/// The channel's writing end. It is locked for a write alone, also with [`super::Serving`] locked, and never
/// the other way round.
pub(super) struct Says {
    pub(super) channel: Channel,
    /// The last word was said.
    pub(super) over: bool,
}

impl Says {
    /// Tells it, unless the last word was said. Gives whether more can be said.
    pub(super) fn tell(&mut self, told: &Told) -> bool {
        if !self.over && self.channel.tell(told).is_err() {
            // oso is gone, or reads nothing: the reader is to see the end too.
            self.over = true;
            self.channel.stream().shutdown();
        }
        !self.over
    }

    /// Says `told`, after which nothing more is said.
    pub(super) fn last(&mut self, told: &Told) {
        self.tell(told);
        self.over = true;
    }
}

/// Held by a thread of [`super::serve`]'s: if that panics, oso is told, unless the last word was said, and
/// the channel ends, and with it the helper.
pub(super) struct Falls(pub(super) Arc<Mutex<Says>>);

impl Drop for Falls {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // It waits for a write at most, which has its time: never for a call of the screen's.
            let mut says = lock(&self.0);
            says.last(&Told::Failed(Words::new("a fault in the helper")));
            says.channel.stream().shutdown();
        }
    }
}
