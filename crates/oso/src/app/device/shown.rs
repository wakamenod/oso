//! One device's buffer (ADR 0357, step 1): how its device does, when its next still is due, and
//! what its header and its text say.
//!
//! Must not depend on: the editor, the devices' thread or `simctl`'s calls: it is told what came
//! and says what to do.

use std::fs::File;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::{DEVICE_KEYS, DEVICE_LOOKING, DEVICE_STILL, OSO_KEYS};
use oso_render::{LiveImage, PaneImage};

use super::live::{End, Ended};
use super::simctl::Handle;
use super::which::{DeviceId, Way};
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
    /// The last frame of a live picture, shown in place of `image` until a newer still's pixels
    /// come.
    pub(super) live: Option<LiveImage>,
    /// The size of the still `image` is of, or the last one there was.
    pub(super) size: Option<(u32, u32)>,
}

/// A device a buffer shows.
pub(super) struct Shown {
    pub(super) id: DeviceId,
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
    /// It was asked for again while the wait for its boot was stopping: that wait's end starts
    /// another.
    pub(super) again: bool,
    /// A still is on its way.
    pub(super) taking: bool,
    /// When the next still is due; `None` for no more by themselves.
    pub(super) next: Option<Instant>,
    /// The still on its way is of before the device was shut down here.
    stale: bool,
    pub(super) watch: Watch,
    /// Its picture is live: the last thing that came was a frame, and more come as it moves.
    moving: bool,
    /// Whether it takes touches, as its live picture says; `None` while that is not known.
    hands: Option<bool>,
    /// How oso turned it last. Else its picture says.
    held: Option<Way>,
}

/// How its live picture does (ADR 0357, step 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Watch {
    /// None runs. One starts once a window shows the device while it is on.
    Idle,
    /// The one of this number runs, or starts.
    Runs(u64),
    /// It ended, and none starts until the person asks again.
    Ended,
}

/// What is due for the live picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Due {
    Start,
    Stop,
}

impl Shown {
    pub(super) fn new((id, name, system): (DeviceId, String, String), buffer: BufferId) -> Self {
        Self {
            id,
            name,
            system,
            buffer,
            state: State::On(None),
            turned_on: false,
            picture: Picture::default(),
            boot: None,
            again: false,
            taking: false,
            next: None,
            stale: false,
            watch: Watch::Idle,
            moving: false,
            hands: None,
            held: None,
        }
    }

    /// Which way to turn it now: on its side if it is upright, and else upright. What oso did last
    /// goes before its picture, as an app that does not turn stays upright in it.
    pub(super) fn turns(&mut self) -> Way {
        let held = self.held.unwrap_or_else(|| {
            let (width, height) = self.shape();
            if width > height {
                Way::Sideways
            } else {
                Way::Upright
            }
        });
        let way = match held {
            Way::Upright => Way::Sideways,
            Way::Sideways => Way::Upright,
        };
        self.held = Some(way);
        way
    }

    /// The turn asked for came to an end at `now`. After one that failed its picture says again.
    pub(super) fn turned(&mut self, done: bool, now: Instant) {
        if done {
            self.wanted(now);
        } else {
            self.held = None;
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
        self.ask_again();
        self.boot = Some(handle);
        self.again = false;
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

    /// Asks for a still now, as after a hot reload. Not while it boots, nor while its picture is
    /// live, which is newer than any still.
    pub(super) fn wanted(&mut self, now: Instant) {
        if !matches!(self.state, State::Booting(_)) && !self.moving {
            self.next = Some(now);
        }
    }

    /// The person asks for its picture: `g`, `device-open`. A live one that ended is tried again.
    pub(super) fn wanted_again(&mut self, now: Instant) {
        self.ask_again();
        self.wanted(now);
    }

    fn ask_again(&mut self) {
        if self.watch == Watch::Ended {
            self.watch = Watch::Idle;
        }
    }

    /// What is due for the live picture, with a window that shows the device or not (`seen`): it
    /// runs while one does and the device is on, or may be, as stills alone may fail.
    pub(super) fn watch_due(&self, seen: bool) -> Option<Due> {
        let runs = seen && self.may_be_on();
        match self.watch {
            Watch::Idle if runs => Some(Due::Start),
            Watch::Runs(_) if !runs => Some(Due::Stop),
            _ => None,
        }
    }

    fn may_be_on(&self) -> bool {
        matches!(self.state, State::On(_) | State::Failed(_))
    }

    /// Its live picture `run` starts. Stills go on until its first frame; where the last one of
    /// another run shows, the next still waits, as a frame is there sooner.
    pub(super) fn watched(&mut self, run: u64, now: Instant) {
        self.watch = Watch::Runs(run);
        self.hands = None;
        if self.picture.live.is_some() {
            self.next = Some(now + BETWEEN);
        }
    }

    /// Its live picture is stopped here, at `time`, as the header says it.
    pub(super) fn unwatched(&mut self, time: Option<String>, now: Instant) {
        self.watch = Watch::Idle;
        self.stands(time, now);
    }

    /// A frame of `run` came. Whether what the buffer says changed; none if the run is over, or
    /// the device went off with the frame on its way.
    pub(super) fn frame(&mut self, run: u64, image: LiveImage) -> Option<bool> {
        let size = image.size();
        let changed = self.framed_by(run, size)?;
        self.picture.live = Some(image);
        Some(changed)
    }

    /// [`Self::frame`], but for its image.
    pub(super) fn framed_by(&mut self, run: u64, size: (u32, u32)) -> Option<bool> {
        if self.watch != Watch::Runs(run) || !self.may_be_on() {
            return None;
        }
        // No still is newer: what there is of the last one goes.
        self.picture = Picture {
            size: Some(size),
            ..Picture::default()
        };
        self.next = None;
        if !matches!(self.state, State::On(_)) {
            self.state = State::On(None);
        }
        Some(!std::mem::replace(&mut self.moving, true))
    }

    /// The helper of `run` ended, and another starts.
    pub(super) fn stopped(&mut self, run: u64, time: Option<String>, now: Instant) {
        if self.watch == Watch::Runs(run) {
            self.stands(time, now);
        }
    }

    /// Whether the device of `run` takes touches, `None` as it is not known. Whether what the
    /// buffer says changed.
    pub(super) fn told_hands(&mut self, run: u64, hands: Option<bool>) -> bool {
        if self.watch != Watch::Runs(run) {
            return false;
        }
        let before = self.refuses();
        self.hands = hands;
        self.refuses() != before
    }

    /// The run of its live picture, if it may be touched.
    pub(super) fn touchable(&self) -> Option<u64> {
        match self.watch {
            Watch::Runs(run) if self.moving && self.hands == Some(true) => Some(run),
            _ => None,
        }
    }

    /// Its picture is live, as its header says.
    pub(super) fn is_live(&self) -> bool {
        self.moving && matches!(self.state, State::On(_))
    }

    /// Its picture is live, and it takes no touch.
    pub(super) fn refuses(&self) -> bool {
        self.moving && self.hands == Some(false)
    }

    /// `run` ended by itself: whether it was still wanted.
    pub(super) fn live_ended(
        &mut self,
        run: u64,
        ended: &Ended,
        time: Option<String>,
        now: Instant,
    ) -> bool {
        if self.watch != Watch::Runs(run) {
            return false;
        }
        match ended {
            // Nothing runs for a device that is not on; the next starts once it is.
            Ended::Helper(End::Off) => self.is_off(),
            Ended::Helper(End::Gone) => self.is_gone(),
            // It went off here before its helper saw it: nothing is missed.
            _ if !self.may_be_on() => {
                self.watch = Watch::Idle;
                return false;
            }
            _ => {
                self.stands(time, now);
                self.watch = Watch::Ended;
                return true;
            }
        }
        self.watch = Watch::Idle;
        true
    }

    /// No frame comes any more. The last stays, as a still of `time`, until a newer picture
    /// comes, and stills go on.
    fn stands(&mut self, time: Option<String>, now: Instant) {
        if std::mem::take(&mut self.moving) {
            self.state = State::On(time);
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
        // The live picture is newer, and knows more, but for a device that is not on any more.
        if self.moving && !matches!(still, Err(Lost::Off | Lost::Gone)) {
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
            Err(Lost::Gone) => self.is_gone(),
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

    fn is_gone(&mut self) {
        self.turned_on = false;
        self.stale = self.taking;
        self.becomes(State::Gone);
    }

    /// An agent's look, which can see it while no window does, found it off or gone.
    pub(super) fn found(&mut self, off: bool) {
        if off {
            self.is_off();
        } else {
            self.is_gone();
        }
    }

    /// Its state is `state` now: the last picture goes, never to be taken for the device as it is,
    /// and no still comes by itself.
    pub(super) fn becomes(&mut self, state: State) {
        if !matches!(state, State::On(_)) {
            self.held = None;
        }
        self.state = state;
        self.next = None;
        self.moving = false;
        self.picture = Picture {
            size: self.picture.size,
            ..Picture::default()
        };
    }

    /// What its header says at the right, with who gets what is typed, and whether its screen is
    /// searched for what can be pressed.
    pub(super) fn note(&self, device_has_keys: bool, searched: bool) -> String {
        match &self.state {
            State::Booting(_) | State::TurningOn => "booting".into(),
            State::On(_) if self.refuses() => "live · no touch".into(),
            State::On(_) if self.moving && device_has_keys => DEVICE_KEYS.into(),
            State::On(_) if self.moving && searched => DEVICE_LOOKING.into(),
            State::On(_) if self.moving => OSO_KEYS.into(),
            State::On(None) => DEVICE_STILL.into(),
            State::On(Some(time)) => format!("{DEVICE_STILL} {time}"),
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
            State::On(_) if self.moving => vec![one(format!("{name} is live."))],
            State::On(Some(time))
                if self.picture.image.is_some() || self.picture.live.is_some() =>
            {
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
