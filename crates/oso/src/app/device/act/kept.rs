//! The elements of an agent's last look, which it may act on (ADR 0357, step 8).
//!
//! Must not depend on: the app, or what is done with one. An element's name is not kept.

use std::time::{Duration, Instant};

use oso_device::client::Things;
use oso_device::message::{Kind, Place};

use super::OLD;
use crate::channel::protocol::device::On;

/// How long they count.
pub(super) const COUNTS: Duration = Duration::from_secs(60);

pub(super) const NO_SUCH: &str = "That look has no such element: look again";

/// The elements of an agent's last look, which the helper keeps.
#[derive(Debug)]
pub(in crate::app::device) struct Kept {
    /// What the agent calls the look.
    word: String,
    pub(super) run: u64,
    /// The client's number of it.
    pub(super) look: u32,
    at: Instant,
    things: Vec<(Kind, Place)>,
    /// A text goes into one of them, so that the helper keeps it until then.
    types: Option<Instant>,
}

impl Kept {
    pub(in crate::app::device) fn new(
        word: String,
        (run, look): (u64, u32),
        at: Instant,
        things: &Things,
    ) -> Self {
        let things = things.all.iter().map(|its| (its.kind, its.place)).collect();
        Self {
            word,
            run,
            look,
            at,
            things,
            types: None,
        }
    }

    /// When the helper need not keep it any more.
    pub(in crate::app::device) fn ends(&self) -> Instant {
        let counts = self.at + COUNTS;
        self.types.map_or(counts, |until| until.max(counts))
    }

    /// The helper types into one of its things, until then at the latest, or no more.
    pub(in crate::app::device) fn types(&mut self, until: Option<Instant>) {
        self.types = until;
    }

    /// The element `on` names, if it still counts.
    pub(super) fn thing(&self, on: &On, now: Instant) -> Result<Thing, &'static str> {
        if self.word != on.look || now >= self.at + COUNTS {
            return Err(OLD);
        }
        let at = on.element.checked_sub(1).ok_or(NO_SUCH)?;
        let (kind, place) = *self.things.get(usize::from(at)).ok_or(NO_SUCH)?;
        Ok(Thing {
            run: self.run,
            look: self.look,
            at,
            kind,
            place,
        })
    }
}

/// An element to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Thing {
    pub(super) run: u64,
    pub(super) look: u32,
    pub(super) at: u16,
    pub(super) kind: Kind,
    pub(super) place: Place,
}
