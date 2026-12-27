//! One device's buffer (ADR 0357, step 1): how its device does, when its next still is due, and
//! what its header and its text say.
//!
//! Must not depend on: the editor, the devices' thread or `simctl`'s calls: it is told what came
//! and says what to do.

use std::fs::File;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_render::{LiveImage, PaneImage};

use super::simctl::{Handle, Udid};
use super::words::{Sentence, key, words};
use super::worker::Lost;

/// How long after a still came the next one is taken (the author, 2026-12-25).
const BETWEEN: Duration = Duration::from_secs(2);

/// How a device does, as its header says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum State {
    /// Its boot is waited for since then.
    Booting(Instant),
    /// Its boot goes on, and is waited for no more.
    TurningOn,
    /// It is on, and stills are taken; the time of the last, as the header says it.
    On(Option<String>),
    Off,
    Failed(String),
    Gone,
}

/// Its picture, and what was asked of the view helper for it.
#[derive(Default)]
pub(super) struct Picture {
    /// The last still, open, whose name is gone.
    pub(super) file: Option<File>,
    /// Nothing was asked of it yet.
    pub(super) fresh: bool,
    /// Its size, as the view helper read it.
    pub(super) coming: Option<(u32, u32)>,
    /// The box its pixels were asked to fit.
    pub(super) asked: Option<(u32, u32)>,
    /// The box its window has now, and since when, if that is another.
    pub(super) resized: Option<((u32, u32), Instant)>,
    /// When its pixels are asked for again, to fit that.
    pub(super) refit: Option<Instant>,
    /// The request not answered yet.
    pub(super) waits: Option<u64>,
    pub(super) image: Option<PaneImage>,
    /// The newest frame of a picture that moves, shown in place of `image`.
    pub(super) live: Option<LiveImage>,
    /// The size of the still `image` is of, or the last one there was.
    pub(super) size: Option<(u32, u32)>,
}

/// A device a buffer shows.
pub(super) struct Shown {
    pub(super) udid: Udid,
    pub(super) name: String,
    /// Its system, as `iOS 26.5`.
    pub(super) system: String,
    pub(super) buffer: BufferId,
    pub(super) state: State,
    /// oso turned it on, and asks before it shuts it down.
    pub(super) turned_on: bool,
    pub(super) picture: Picture,
    /// Stops the wait for its boot.
    pub(super) boot: Option<Arc<Handle>>,
    /// A still is on its way.
    pub(super) taking: bool,
    /// When the next still is due; `None` for no more by themselves.
    pub(super) next: Option<Instant>,
    /// The still on its way is of before the device was shut down here.
    stale: bool,
}

impl Shown {
    pub(super) fn new((udid, name, system): (Udid, String, String), buffer: BufferId) -> Self {
        Self {
            udid,
            name,
            system,
            buffer,
            state: State::On(None),
            turned_on: false,
            picture: Picture::default(),
            boot: None,
            taking: false,
            next: None,
            stale: false,
        }
    }

    /// The shape of its screen before a still said its size: a usual iPad's or iPhone's.
    pub(super) fn shape(&self) -> (u32, u32) {
        let usual = if self.name.starts_with("iPad") {
            (820, 1180)
        } else {
            (402, 874)
        };
        self.picture.size.unwrap_or(usual)
    }

    /// Its boot is waited for from `now`, stopped by `handle`.
    pub(super) fn boots(&mut self, handle: Arc<Handle>, now: Instant) {
        self.becomes(State::Booting(now));
        self.boot = Some(handle);
    }

    /// The wait for its boot ended: with it on, with it still turning on, or with why it did not.
    pub(super) fn booted(&mut self, up: Result<bool, String>, now: Instant) {
        // Shut down meanwhile, or asked for again: told of already.
        if self.boot.take().is_none() {
            return;
        }
        match up {
            Ok(true) => {
                self.becomes(State::On(None));
                self.next = Some(now);
            }
            Ok(false) => self.becomes(State::TurningOn),
            Err(why) => self.becomes(State::Failed(why)),
        }
    }

    /// Whether to take a still now: one is due, none is on its way, a window shows the device and
    /// oso has the `focus`.
    pub(super) fn due(&self, now: Instant, (seen, focus): (bool, bool)) -> bool {
        seen && focus && !self.taking && self.next.is_some_and(|next| next <= now)
    }

    /// When to look at [`Self::due`] again, if a time alone makes one due.
    pub(super) fn wakes(&self, now: Instant, seen: (bool, bool)) -> Option<Instant> {
        if let (State::Booting(since), true) = (&self.state, seen.0) {
            // The next whole second its text counts.
            let seconds = now.duration_since(*since).as_secs() + 1;
            return Some(*since + Duration::from_secs(seconds));
        }
        self.next.filter(|_| seen == (true, true) && !self.taking)
    }

    /// Asks for a still now: `g`, a hot reload. Not while it boots.
    pub(super) fn wanted(&mut self, now: Instant) {
        if !matches!(self.state, State::Booting(_)) {
            self.next = Some(now);
        }
    }

    /// A still is asked of the thread.
    pub(super) fn takes(&mut self) {
        self.taking = true;
        self.next = None;
    }

    /// The still came at `time`, as the header says it, or what became of the device. One that
    /// comes after the device was shut down here, or while it boots, changes nothing.
    pub(super) fn took(&mut self, still: Result<File, Lost>, time: Option<String>, now: Instant) {
        self.taking = false;
        let stale = std::mem::take(&mut self.stale);
        if stale || matches!(self.state, State::Booting(_)) {
            return;
        }
        match still {
            Ok(file) => {
                self.state = State::On(time);
                self.picture.file = Some(file);
                self.picture.fresh = true;
                // One wanted meanwhile, as by a hot reload, comes at once.
                self.next = self.next.or(Some(now + BETWEEN));
            }
            Err(Lost::Booting) => self.becomes(State::TurningOn),
            Err(Lost::Off) => self.is_off(),
            Err(Lost::Gone) => {
                self.turned_on = false;
                self.becomes(State::Gone);
            }
            Err(Lost::Failed(why)) => self.becomes(State::Failed(why)),
        }
    }

    /// It is off, whoever turned it off.
    pub(super) fn is_off(&mut self) {
        self.turned_on = false;
        self.boot = None;
        self.stale = self.taking;
        self.becomes(State::Off);
    }

    /// Its state is `state` now: the last picture goes, never to be taken for the device as it is,
    /// and no still comes by itself.
    pub(super) fn becomes(&mut self, state: State) {
        self.state = state;
        self.next = None;
        self.picture = Picture {
            size: self.picture.size,
            ..Picture::default()
        };
    }

    /// What its header says at the right.
    pub(super) fn note(&self) -> String {
        match &self.state {
            State::Booting(_) | State::TurningOn => "booting".into(),
            State::On(None) => "still".into(),
            State::On(Some(time)) => format!("still {time}"),
            State::Off => "off".into(),
            State::Failed(_) => "failed".into(),
            State::Gone => "gone".into(),
        }
    }

    /// Whether its frame shows: not for a device that is no more.
    pub(super) fn framed(&self) -> bool {
        self.state != State::Gone
    }

    /// What its text says, which shows where no picture does.
    pub(super) fn says(&self, now: Instant) -> Vec<Sentence> {
        let name = &self.name;
        let one = |text: String| Sentence::new(words(&text));
        match &self.state {
            State::Booting(since) => {
                let seconds = now.duration_since(*since).as_secs();
                vec![
                    one(format!("{name} is turning on…")),
                    one(format!("{seconds} s")).beside(),
                    Sentence::new(key("C-g").chain(words("stops waiting."))),
                ]
            }
            State::TurningOn => vec![
                one(format!("{name} is still turning on.")),
                Sentence::new(key("g").chain(words("looks again."))),
            ],
            State::On(Some(time)) if self.picture.image.is_some() => {
                vec![one(format!("{name} as it was at {time}."))]
            }
            State::On(_) => vec![one(format!("The first picture of {name} is on its way…"))],
            State::Off => vec![
                one(format!("{name} is off.")),
                Sentence::new(key("M-x device-open").chain(words("turns it on."))),
            ],
            State::Failed(why) => vec![
                one(format!("There is no picture of {name}.")),
                one(why.clone()),
                Sentence::new(key("g").chain(words("tries again."))),
            ],
            State::Gone => vec![
                one(format!("{name} is no longer there.")),
                Sentence::new(key("M-x device-open").chain(words("chooses another."))),
            ],
        }
    }
}

#[cfg(test)]
mod tests;
