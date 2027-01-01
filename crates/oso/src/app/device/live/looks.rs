//! An agent's look at a device lent to it (ADR 0357, steps 7 and 8), on the frames' thread: the newest
//! picture, and what is on the screen with names.
//!
//! Must not depend on: a loan, an agent, a window or what is told of a look.
//!
//! - A look holds the device's live picture itself. A window's is the same one; with none, a helper
//!   starts for the look and ends with it. Of an emulator it always does, and that one never touches the device.
//! - The elements are asked for first, so that the picture is not older than they are.
//! - It is over after [`WITHIN`], with what there is by then. It never waits for a buffer of the
//!   GPU's, and never keeps a frame.
//! - What is on the screen is kept by the helper after the look if that was asked for, so that the
//!   agent can act on a thing of it ([`super::kept`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_device::client::{Names, State, Things};
use oso_device::message::NoElements;

use super::{DeviceId, Ended, Pictures, Serving, Whose};
use crate::channel::protocol::device::What;

/// How long a look may take, its helper's start included.
pub(super) const WITHIN: Duration = Duration::from_secs(10);

/// A look asked for.
#[derive(Clone, Debug)]
pub(in crate::app::device) struct Ask {
    pub id: DeviceId,
    /// Its own number, by which it is answered.
    pub number: u64,
    pub what: What,
    /// The helper keeps what is on the screen, for an act.
    pub keep: bool,
}

/// What a look saw.
#[derive(PartialEq, Eq)]
pub(in crate::app) struct Sight {
    /// The size of the newest frame.
    pub size: (u32, u32),
    /// Its pixels in RGB, if they were asked for.
    pub rgb: Option<Vec<u8>>,
    /// What is on the screen, if that was asked for, or why it is not known.
    pub things: Option<Result<Arc<Things>, Unseen>>,
    /// The client's number of the look, if the helper keeps it.
    pub kept: Option<u32>,
}

impl std::fmt::Debug for Sight {
    /// Nothing of what was seen.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sight({}x{})", self.size.0, self.size.1)
    }
}

/// Why a look has no elements.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Unseen {
    None(NoElements),
    /// The person's own search or tap came first.
    Stopped,
    /// They did not come in time.
    Late,
}

/// Why a look saw nothing.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) enum Blind {
    Ended(Ended),
    /// No picture came within [`WITHIN`].
    Late,
}

/// A look under way.
pub(super) struct Looking {
    ask: Ask,
    pictures: Box<dyn Pictures>,
    until: Instant,
    names: Asked,
    /// The client's number of the look the helper keeps, until that is told.
    kept: Option<u32>,
}

/// How its question for names does.
enum Asked {
    NotYet,
    /// The client's own number of it.
    Out(u32),
    Over(Option<Result<Arc<Things>, Unseen>>),
}

impl Looking {
    fn new(ask: Ask, pictures: Box<dyn Pictures>, now: Instant) -> Self {
        let names = if ask.what.elements() {
            Asked::NotYet
        } else {
            Asked::Over(None)
        };
        Self {
            ask,
            pictures,
            until: now + WITHIN,
            names,
            kept: None,
        }
    }

    /// What came of it, once it is over.
    fn step(&mut self, now: Instant) -> Option<Result<Sight, Blind>> {
        let late = now >= self.until;
        match self.pictures.state() {
            State::Ended(end) => return Some(Err(Blind::Ended(Ended::Helper(end)))),
            // A frame there is may be the helper's that ended.
            State::Starting => return late.then_some(Err(Blind::Late)),
            State::Live => {}
        }
        if matches!(self.names, Asked::NotYet) {
            self.names = match self.pictures.find_names() {
                Some(its) => Asked::Out(its),
                None => Asked::Over(Some(Err(Unseen::None(NoElements::Silent)))),
            };
        }
        if let Asked::Out(its) = self.names {
            let seen = match self.pictures.names(its) {
                Some(Names::Looking) if late => Err(Unseen::Late),
                Some(Names::Looking) => return None,
                Some(Names::Seen(things)) => Ok(things),
                Some(Names::None(why)) => Err(Unseen::None(why)),
                Some(Names::Stopped) => Err(Unseen::Stopped),
                None => Err(Unseen::None(NoElements::Silent)),
            };
            if self.ask.keep && seen.is_ok() {
                self.kept = Some(its);
            } else {
                self.pictures.leave_names(its);
            }
            self.names = Asked::Over(Some(seen));
        }
        let mut frame = None;
        let pixels = self.ask.what.picture();
        self.pictures.newest(&mut |_, size, stride, rows| {
            frame = Some((size, pixels.then(|| rgb(size, stride, rows))));
        });
        let Some((size, rgb)) = frame else {
            return late.then_some(Err(Blind::Late));
        };
        let things = match std::mem::replace(&mut self.names, Asked::Over(None)) {
            Asked::Over(things) => things,
            Asked::NotYet | Asked::Out(_) => None,
        };
        Some(Ok(Sight {
            size,
            rgb,
            things,
            kept: self.kept.take(),
        }))
    }
}

impl Drop for Looking {
    /// A look given up on: the helper looks for nobody.
    fn drop(&mut self) {
        let out = match self.names {
            Asked::Out(its) => Some(its),
            _ => self.kept,
        };
        if let Some(its) = out {
            self.pictures.leave_names(its);
        }
    }
}

impl<I> Serving<I> {
    /// Begins the look `ask`.
    pub(super) fn looks_at(&mut self, ask: Ask, now: Instant) {
        match (self.start)(&ask.id, Whose::Look) {
            Ok(pictures) => self.looking.push(Looking::new(ask, pictures, now)),
            Err(ended) => (self.seen)(ask.id, ask.number, Err(Blind::Ended(ended))),
        }
    }

    /// The look of this number is asked for no more.
    pub(super) fn leaves_look(&mut self, number: u64) {
        self.looking.retain(|looking| looking.ask.number != number);
    }

    /// Tells of the looks that are over, and says when the first of the others has to be.
    pub(super) fn look_on(&mut self, now: Instant) -> Option<Instant> {
        let seen = &self.seen;
        self.looking.retain_mut(|looking| {
            let Some(saw) = looking.step(now) else {
                return true;
            };
            seen(looking.ask.id.clone(), looking.ask.number, saw);
            false
        });
        self.looking.iter().map(|looking| looking.until).min()
    }
}

/// The rows of a frame in BGRA, `stride` bytes each, as RGB with nothing between them.
fn rgb((width, height): (u32, u32), stride: u32, rows: &[u8]) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let mut rgb = Vec::with_capacity(width * height * 3);
    for row in rows.chunks(stride.max(1) as usize).take(height) {
        for pixel in row.chunks_exact(4).take(width) {
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    rgb
}

#[cfg(test)]
pub(super) mod tests;
