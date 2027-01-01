//! What oso is told of an agent's act: whether its last touch or press went on to the device (ADR 0357, step 8;
//! ADR 0380, step 7).
//!
//! Must not depend on: which device it is, or how it takes a touch.
//!
//! - What this helper left out is a no at once. Of the rest the [`super::Screen`] says it, when it knows.
//! - Its answer may come on any thread, so it takes the lock of the channel's writing end alone.

use std::sync::Arc;

use oso_device::message::Told;

use super::{Serving, lock};

impl Serving {
    /// Answers the question of this number.
    pub(super) fn says_if_it_went(&mut self, number: u32) {
        let handed = self.handed;
        let says = Arc::clone(&self.says);
        let told = move |on| {
            lock(&says).tell(&Told::Handed { number, on });
        };
        match self.hand().filter(|_| handed) {
            Some(screen) => screen.went(Box::new(told)),
            None => told(false),
        }
    }
}
