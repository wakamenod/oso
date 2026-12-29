//! What is on a device's screen, with names, as oso asks its helper for an agent (ADR 0357, step 7):
//! one look at a time, each with a number of its own.
//!
//! Must not depend on: who may look, how the helper finds it, or how long oso waits.
//!
//! - It is apart from the person's search, which it never replaces. That or the look before a tap
//!   ends it: then it is [`Names::Stopped`].
//! - A look ends with its helper: then there is none.
//! - A helper is not trusted: more than [`MAX_PLACES`], or a part after the last, breaks the
//!   protocol.

use std::sync::Arc;

use super::elements::Wrong;
use super::{Live, Shared};
use crate::message::{Asked, MAX_PLACES, Named, NamesPart, NoElements};

/// How a look does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Names {
    /// The helper looks.
    Looking,
    /// This is all of it.
    Seen(Arc<Things>),
    /// There is no answer.
    None(NoElements),
    /// The person's own search or tap came first.
    Stopped,
}

/// What a look found.
#[derive(Debug, PartialEq, Eq)]
pub struct Things {
    /// From the top to the bottom.
    pub all: Vec<Named>,
    /// The whole screen was looked at in the time there was.
    pub whole: bool,
    /// Something moved, and is not among them.
    pub moved: bool,
}

/// The look that is not over.
pub(super) struct Looks {
    number: u32,
    names: Names,
    /// What came before the last part.
    parts: Vec<Named>,
}

impl Live {
    /// Has the helper look what is on the screen, with names, in the place of a look before. The
    /// look's number, if it was asked: only while the picture is live. As with [`Self::touch`], not
    /// for the UI thread.
    pub fn find_names(&self) -> Option<u32> {
        let shared = &self.0.0;
        let look = {
            let mut seen = shared.seen();
            seen.looks = seen.looks.wrapping_add(1);
            seen.names = Some(Looks {
                number: seen.looks,
                names: Names::Looking,
                parts: Vec::new(),
            });
            seen.looks
        };
        let sent = shared.ask(Asked::Names { look });
        if !sent {
            shared.forget_look(look);
        }
        sent.then_some(look)
    }

    /// How the look of this number does; `None` if it is over.
    pub fn names(&self, look: u32) -> Option<Names> {
        let mut seen = self.0.0.seen();
        seen.told = false;
        let its = seen.names.as_ref().filter(|its| its.number == look)?;
        Some(its.names.clone())
    }

    /// The look of this number is over.
    pub fn leave_names(&self, look: u32) {
        if self.0.0.forget_look(look) {
            self.0.0.ask(Asked::LeaveNames { look });
        }
    }
}

impl Shared {
    /// Whether that was the look there is.
    fn forget_look(&self, look: u32) -> bool {
        (self.seen().names)
            .take_if(|its| its.number == look)
            .is_some()
    }

    /// The helper told `part` of what this look found.
    pub(super) fn named(&self, look: u32, part: NamesPart) -> Result<(), Wrong> {
        let mut seen = self.seen();
        let Some(its) = seen.names.as_mut().filter(|its| its.number == look) else {
            return Ok(());
        };
        if its.names != Names::Looking {
            return Err(Wrong);
        }
        let end = match part {
            NamesPart::One(_) if its.parts.len() >= MAX_PLACES => return Err(Wrong),
            NamesPart::One(named) => {
                // It is no news before the last.
                its.parts.push(named);
                return Ok(());
            }
            NamesPart::Last { whole, moved } => Names::Seen(Arc::new(Things {
                all: std::mem::take(&mut its.parts),
                whole,
                moved,
            })),
            NamesPart::None(why) => Names::None(why),
            NamesPart::Stopped => Names::Stopped,
        };
        drop(seen);
        self.change(|seen| {
            if let Some(its) = seen.names.as_mut().filter(|its| its.number == look) {
                its.names = end;
            }
        });
        Ok(())
    }
}
