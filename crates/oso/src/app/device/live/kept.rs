//! An agent's last look at a device that a window shows (ADR 0357, step 8), on the frames' thread: the
//! helper keeps it, says before a touch whether a thing of it is still there, and types a text into it.
//!
//! Must not depend on: a loan, an agent, what is done with the answer, or a thing's name.
//!
//! - A look has the client's own number. It counts for the helper that gave it alone: another one does
//!   not know it, which is told as a device that did not answer.
//! - Each question is answered once, also if it could not be asked. A text that was not typed as it could
//!   not be asked for is one that did not reach its field.
//! - Whether an act's touches went on to the device is asked behind them, and told once: that they did, or
//!   that it is not known.
//! - A text printed for debugging says neither what nor how long it is.

use std::fmt;

use oso_device::client::{Handed, Look, Typing};
use oso_device::message::{TextOver, Typed};

use super::{DeviceId, Feed};

/// What is asked of a look that was kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app::device) struct Ask {
    pub id: DeviceId,
    pub run: u64,
    /// The client's number of the look.
    pub look: u32,
    pub does: Does,
}

/// A text as the keys that type it.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::app::device) struct Text(pub Vec<Typed>);

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Text(..)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app::device) enum Does {
    /// The helper looks whether the thing `at` of it is still there, for the act of this `number`.
    Look { number: u64, at: u16 },
    /// The helper types into the field `at` of it, for the act of this `number`.
    Type { number: u64, at: u16, text: Text },
    /// It types no more, and leaves the keyboard as it is if the `person` uses the device now.
    Stop { person: bool },
    /// It is over: the helper keeps nothing of it.
    Leave,
}

/// A question not answered yet.
pub(super) struct Still {
    number: u64,
    /// The look's number, or `None` if it was not asked: the helper is gone, or knows no such look.
    look: Option<u32>,
}

/// Whether an act's touches went on to the device, not answered yet.
pub(super) struct Handing {
    /// The act's number.
    number: u64,
    /// The question's, or `None` if it was not asked.
    asked: Option<u32>,
}

impl<I> Feed<I> {
    /// Asks whether the touches of the act of this number went on to the device.
    pub(super) fn asks_handed(&mut self, number: u64) {
        let asked = self.pictures.ask_handed();
        self.handed = Some(Handing { number, asked });
    }

    /// Whether they did, once that is answered or cannot be any more, with the number of the act.
    pub(super) fn was_handed(&mut self) -> Option<(u64, bool)> {
        let its = self.handed.as_ref()?;
        let how = (its.asked).map_or(Handed::Unknown, |asked| self.pictures.handed(asked));
        if how == Handed::Waits {
            return None;
        }
        let number = its.number;
        self.handed = None;
        Some((number, how == Handed::On))
    }

    /// Does what `ask` says.
    pub(super) fn asks_of_kept(&mut self, ask: Ask) {
        match ask.does {
            Does::Type { number, at, text } => {
                let asked = self.pictures.type_into(ask.look, at, &text.0);
                self.typing = Some(Still {
                    number,
                    look: asked.then_some(ask.look),
                });
            }
            Does::Stop { person } => self.pictures.stop_typing(ask.look, person),
            Does::Look { number, at } => {
                let asked = self.pictures.look_at_name(ask.look, at);
                self.still = Some(Still {
                    number,
                    look: asked.then_some(ask.look),
                });
            }
            Does::Leave => {
                self.still.take_if(|still| still.look == Some(ask.look));
                self.typing.take_if(|typing| typing.look == Some(ask.look));
                self.pictures.leave_names(ask.look);
            }
        }
    }

    /// Whether the thing last asked about is there, `None` if the device did not say, with the number
    /// of the act.
    pub(super) fn still_there(&mut self) -> Option<(u64, Option<bool>)> {
        let still = self.still.as_ref()?;
        let there = match still.look.and_then(|look| self.pictures.name_look(look)) {
            Some(Look::Looking) => return None,
            Some(Look::Looked(there)) => there,
            None => None,
        };
        let number = still.number;
        self.still = None;
        Some((number, there))
    }

    /// How the text last typed ended, once it did, with the number of the act.
    pub(super) fn typed(&mut self) -> Option<(u64, TextOver)> {
        let its = self.typing.as_ref()?;
        let how = match its.look.map(|look| self.pictures.typing(look)) {
            Some(Some(Typing::Types)) => return None,
            Some(Some(Typing::Over(how))) => how,
            // The helper that typed went.
            Some(None) => TextOver::Partly,
            None => TextOver::NoFocus,
        };
        let number = its.number;
        self.typing = None;
        Some((number, how))
    }
}

#[cfg(test)]
pub(super) mod tests;
