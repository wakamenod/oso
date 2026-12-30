//! A text an agent types into a field of its last look (ADR 0357, step 8), as oso asks its helper for it.
//!
//! Must not depend on: who may type, what the text is, or how long oso waits.
//!
//! - The text goes to the helper at once and is not kept here.
//! - One text of a look at a time. The helper answers each once, also one that was stopped.

use super::elements::Wrong;
use super::{Live, Names, Shared};
use crate::message::{Asked, Keys, MAX_KEYS, PART_KEYS, TextOver, Typed};

/// How a text does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    /// The helper types.
    Types,
    /// It is over.
    Over(TextOver),
}

impl Live {
    /// Has the helper type `keys` into the field `at` of this look, which was just tapped. Whether it was
    /// asked: not before the look has its answer, during another text, or with none or more than
    /// [`MAX_KEYS`].
    pub fn type_into(&self, look: u32, at: u16, keys: &[Typed]) -> bool {
        let shared = &self.0.0;
        if keys.is_empty() || keys.len() > MAX_KEYS {
            return false;
        }
        {
            let mut seen = shared.seen();
            let Some(its) = seen.names.as_mut().filter(|its| its.number == look) else {
                return false;
            };
            if !matches!(its.names, Names::Seen(_)) || its.typing == Some(Typing::Types) {
                return false;
            }
            its.typing = Some(Typing::Types);
        }
        let mut parts = keys.chunks(PART_KEYS).peekable();
        while let Some(part) = parts.next() {
            let last = parts.peek().is_none();
            let sent = Keys::new(part).is_some_and(|keys| {
                shared.ask(Asked::Type {
                    look,
                    at,
                    last,
                    keys,
                })
            });
            if !sent {
                if let Some(its) = &mut shared.seen().names
                    && its.number == look
                {
                    its.typing = None;
                }
                return false;
            }
        }
        true
    }

    /// How the last text for a field of this look does.
    pub fn typing(&self, look: u32) -> Option<Typing> {
        let mut seen = self.0.0.seen();
        seen.told = false;
        let its = seen.names.as_ref().filter(|its| its.number == look)?;
        its.typing
    }

    /// No more is typed into a field of this look, nor is its keyboard changed back if the `person` uses
    /// the device now.
    pub fn stop_typing(&self, look: u32, person: bool) {
        self.0.0.ask(Asked::StopTyping { look, person });
    }
}

impl Shared {
    /// The text for a field of this look is over.
    pub(super) fn text_over(&self, look: u32, how: TextOver) -> Result<(), Wrong> {
        if (self.seen().names.as_ref()).is_none_or(|its| its.number != look) {
            return Ok(());
        }
        self.change(|seen| {
            let Some(its) = seen.names.as_mut().filter(|its| its.number == look) else {
                return Ok(());
            };
            match &mut its.typing {
                Some(typing @ Typing::Types) => {
                    *typing = Typing::Over(how);
                    Ok(())
                }
                _ => Err(Wrong),
            }
        })
    }
}
