//! What can be pressed on a device's screen, as oso asks its helper (ADR 0357, step 5): one search
//! at a time, each with a number of its own.
//!
//! Must not depend on: how the helper searches, how long oso waits, or the letters.
//!
//! - What a helper says of a search that is over is dropped by its number.
//! - A search ends with its helper: then there is none.
//! - A helper is not trusted: more than [`MAX_PLACES`], a part after the last, or a word about a
//!   place nobody asked for breaks the protocol.

use std::sync::Arc;

use super::{Live, Shared};
use crate::message::{Asked, MAX_PLACES, NoElements, Part, Place};

/// How a search does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Elements {
    /// The helper searches.
    Looking,
    /// This is all of it.
    Found(Arc<Found>),
    /// There is no answer.
    None(NoElements),
}

/// What a search found.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    /// From the top to the bottom.
    pub places: Vec<Place>,
    /// The whole screen was searched in the time there was.
    pub whole: bool,
    /// Something moved, and is not among them.
    pub moved: bool,
}

/// What came of the look at one place, before it is pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The helper looks.
    Looking,
    /// Whether it is still there to be pressed; `None` if the device did not answer.
    Looked(Option<bool>),
}

/// The search that is not over.
pub(super) struct Search {
    number: u32,
    elements: Elements,
    /// What came before the last part.
    parts: Vec<Place>,
    look: Option<(u16, Look)>,
}

/// The helper said what it may not.
pub(super) struct Wrong;

impl Live {
    /// Has the helper search the screen, in the place of a search before. The search's number, if
    /// it was asked. As with [`Self::touch`], not for the UI thread.
    pub fn find_elements(&self) -> Option<u32> {
        let shared = &self.0.0;
        let search = {
            let mut seen = shared.seen();
            seen.searches = seen.searches.wrapping_add(1);
            seen.search = Some(Search {
                number: seen.searches,
                elements: Elements::Looking,
                parts: Vec::new(),
                look: None,
            });
            seen.searches
        };
        let sent = shared.ask(Asked::Elements { search });
        if !sent {
            shared.forget(search);
        }
        sent.then_some(search)
    }

    /// How the search of this number does; `None` if it is over.
    pub fn elements(&self, search: u32) -> Option<Elements> {
        let mut seen = self.0.0.seen();
        seen.told = false;
        let its = seen.search.as_ref().filter(|its| its.number == search)?;
        Some(its.elements.clone())
    }

    /// Has the helper look whether the place `at` of this search is still there. Whether it was
    /// asked: not while it still looks at one.
    pub fn look_at(&self, search: u32, at: u16) -> bool {
        let shared = &self.0.0;
        let before = {
            let mut seen = shared.seen();
            let Some(its) = seen.search.as_mut().filter(|its| its.number == search) else {
                return false;
            };
            if matches!(its.look, Some((_, Look::Looking))) {
                return false;
            }
            its.look.replace((at, Look::Looking))
        };
        let sent = shared.ask(Asked::Still { search, at });
        if !sent && let Some(its) = &mut shared.seen().search {
            // Nobody else asked meanwhile, in this search.
            if its.number == search {
                its.look = before;
            }
        }
        sent
    }

    /// What came of the last [`Self::look_at`] of this search.
    pub fn look(&self, search: u32) -> Option<Look> {
        let mut seen = self.0.0.seen();
        seen.told = false;
        let its = seen.search.as_ref().filter(|its| its.number == search)?;
        its.look.map(|(_, look)| look)
    }

    /// The search of this number is over.
    pub fn leave_elements(&self, search: u32) {
        if self.0.0.forget(search) {
            self.0.0.ask(Asked::Leave { search });
        }
    }
}

impl Shared {
    /// Whether that was the search there is.
    fn forget(&self, search: u32) -> bool {
        (self.seen().search)
            .take_if(|its| its.number == search)
            .is_some()
    }

    /// The helper told `part` of what this search found.
    pub(super) fn found(&self, search: u32, part: Part) -> Result<(), Wrong> {
        self.of(search, |its| {
            if its.elements != Elements::Looking {
                return Err(Wrong);
            }
            let end = match part {
                Part::None(why) => Some(Elements::None(why)),
                Part::More(places) => {
                    its.parts.extend(places);
                    None
                }
                Part::Last {
                    places,
                    whole,
                    moved,
                } => {
                    its.parts.extend(places);
                    Some(Elements::Found(Arc::new(Found {
                        places: std::mem::take(&mut its.parts),
                        whole,
                        moved,
                    })))
                }
            };
            let many = match &end {
                Some(Elements::Found(found)) => found.places.len(),
                _ => its.parts.len(),
            };
            if many > MAX_PLACES {
                return Err(Wrong);
            }
            if let Some(end) = end {
                its.elements = end;
            }
            Ok(())
        })
    }

    /// The helper looked at the place `at` of this search.
    pub(super) fn looked(&self, search: u32, at: u16, there: Option<bool>) -> Result<(), Wrong> {
        self.of(search, |its| match &mut its.look {
            Some((asked, look @ Look::Looking)) if *asked == at => {
                *look = Look::Looked(there);
                Ok(())
            }
            _ => Err(Wrong),
        })
    }

    /// Changes this search, if it is not over.
    fn of(
        &self,
        search: u32,
        change: impl FnOnce(&mut Search) -> Result<(), Wrong>,
    ) -> Result<(), Wrong> {
        if (self.seen().search.as_ref()).is_none_or(|its| its.number != search) {
            return Ok(());
        }
        self.change(|seen| match &mut seen.search {
            Some(its) if its.number == search => change(its),
            _ => Ok(()),
        })
    }
}
