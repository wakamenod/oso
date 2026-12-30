//! Whether a touch or a press went on to the device, as oso asks its helper for an agent's act (ADR 0357,
//! step 8): one question at a time, each with a number of its own.
//!
//! Must not depend on: whose touch it was, or how long oso waits.
//!
//! - The question goes behind the touch, so its answer says that the helper has seen to that.
//! - It ends with its helper. Whether the touch went on is not known then.

use super::{Live, Shared};
use crate::message::Asked;

/// What is known of the touches and presses before a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handed {
    /// The helper has not answered.
    Waits,
    /// The last of them went on to the device's input service.
    On,
    /// That is not known: the helper dropped it, or ended before it answered.
    Unknown,
}

impl Live {
    /// Asks whether the last finger's up, or press, before this went on to the device, in the place of a
    /// question before. The question's number, if it was asked. As with [`Self::touch`], not for the UI
    /// thread.
    pub fn ask_handed(&self) -> Option<u32> {
        let shared = &self.0.0;
        let number = {
            let mut seen = shared.seen();
            seen.asks = seen.asks.wrapping_add(1);
            seen.handed = Some((seen.asks, Handed::Waits));
            seen.asks
        };
        shared.ask(Asked::Handed { number }).then_some(number)
    }

    /// What came of the question of this number.
    pub fn handed(&self, number: u32) -> Handed {
        let mut seen = self.0.0.seen();
        seen.told = false;
        let its = seen.handed.filter(|(its, _)| *its == number);
        its.map_or(Handed::Unknown, |(_, how)| how)
    }
}

impl Shared {
    /// The helper answered the question of this number. A second answer, or one to a question that another
    /// took the place of, is nothing.
    pub(super) fn was_handed(&self, number: u32, on: bool) {
        self.change(|seen| {
            if let Some((its, how @ Handed::Waits)) = &mut seen.handed
                && *its == number
            {
                *how = if on { Handed::On } else { Handed::Unknown };
            }
        });
    }
}
