//! The search for what can be pressed on a device (ADR 0357, step 5), on the frames' thread: it asks
//! the helper, and tells what comes of it.
//!
//! Must not depend on: the letters, how long they wait, or a window.
//!
//! - Each device has one search at most. A new one ends the one before.
//! - An end is told once, also if it is the helper's: a search goes with its helper.

use std::sync::Arc;

use oso_device::client::{Elements, Found};
use oso_device::message::NoElements;

pub(super) use oso_device::client::Look;

use super::Feed;

/// What is done for a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app::device) enum Press {
    /// It begins.
    Find,
    /// The helper looks whether the thing of this number is still there.
    Look(u16),
    /// It is over.
    Leave,
}

/// What came of a search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum Seen {
    Found(Result<Arc<Found>, NoElements>),
    /// Whether the thing looked at is still there, `None` if the device did not answer.
    Looked(Option<bool>),
}

/// The search of a device.
pub(super) struct Search {
    number: u64,
    /// The client's own number of it.
    its: u32,
    waits: Waits,
}

/// What is not told yet.
#[derive(PartialEq)]
enum Waits {
    /// Nothing.
    No,
    Found,
    Looked,
    /// It was not asked: the helper is gone.
    Lost(Seen),
}

impl<I> Feed<I> {
    /// Does `press` for the search of this number.
    pub(super) fn searches(&mut self, number: u64, press: Press) {
        match press {
            Press::Find => {
                if let Some(before) = self.search.take() {
                    self.pictures.leave_elements(before.its);
                }
                let its = self.pictures.find_elements();
                self.search = Some(Search {
                    number,
                    its: its.unwrap_or_default(),
                    waits: match its {
                        Some(_) => Waits::Found,
                        None => Waits::Lost(Seen::Found(Err(NoElements::Silent))),
                    },
                });
            }
            Press::Look(at) => {
                if let Some(search) = self.search.as_mut().filter(|its| its.number == number) {
                    search.waits = if self.pictures.look_at(search.its, at) {
                        Waits::Looked
                    } else {
                        Waits::Lost(Seen::Looked(None))
                    };
                }
            }
            Press::Leave => {
                if let Some(search) = self.search.take_if(|its| its.number == number) {
                    self.pictures.leave_elements(search.its);
                }
            }
        }
    }

    /// What came of the search since the last look, with its number.
    pub(super) fn found(&mut self) -> Option<(u64, Seen)> {
        let search = self.search.as_mut()?;
        let seen = match &search.waits {
            Waits::No => return None,
            Waits::Found => Seen::Found(match self.pictures.elements(search.its) {
                Some(Elements::Looking) => return None,
                Some(Elements::Found(found)) => Ok(found),
                Some(Elements::None(why)) => Err(why),
                None => Err(NoElements::Silent),
            }),
            Waits::Looked => Seen::Looked(match self.pictures.look(search.its) {
                Some(Look::Looking) => return None,
                Some(Look::Looked(there)) => there,
                None => None,
            }),
            Waits::Lost(seen) => seen.clone(),
        };
        search.waits = Waits::No;
        Some((search.number, seen))
    }
}

#[cfg(test)]
pub(super) mod tests;
