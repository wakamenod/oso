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
use oso_platform::process::Carried;
use oso_render::LiveImage;

use super::emulator::{NO_WAY_IN, still_runs};
use super::fit::Fit;
use super::fold::Fold;
use super::live::{End, Ended, reason};
use super::picture::Picture;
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
    /// An emulator was asked to shut down, which can take half a minute.
    GoingOff,
    /// It was asked to, and is still on: why.
    StillOn(String),
    Off,
    Failed(String),
    Gone,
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
    /// The size its own settings say, for its frame until a picture says it.
    pub(super) told_size: Option<(u32, u32)>,
    /// The process of an emulator that oso started, by which a later oso tells that it is still that one.
    pub(super) process: Option<Carried>,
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
    /// The size its live picture was asked for in, if that can come in others.
    pub(super) fit: Fit,
    pub(super) fold: Fold,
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
            told_size: None,
            process: None,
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
            fit: Fit::default(),
            fold: Fold::default(),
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
        // It may have turned all the same.
        self.fit.again();
        if done {
            self.wanted(now);
        } else {
            self.held = None;
        }
    }

    /// The shape of its screen. Before a picture said its size it is as its settings say, or a usual iPad's,
    /// iPhone's or Android phone's.
    pub(super) fn shape(&self) -> (u32, u32) {
        let usual = if self.id.is_emulator() {
            (1080, 2400)
        } else if self.name.starts_with("iPad") {
            (820, 1180)
        } else {
            (402, 874)
        };
        (self.picture.size).or(self.told_size).unwrap_or(usual)
    }

    /// Its boot is waited for from `now`, stopped by `handle`.
    pub(super) fn boots(&mut self, handle: Arc<Handle>, now: Instant) {
        self.becomes(State::Booting(now));
        self.ask_again();
        self.boot = Some(handle);
        (self.again, self.fold) = (false, Fold::default());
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
            Err(why) => {
                self.becomes(State::Failed(why));
                if self.id.is_emulator() {
                    // Its picture would only say that it is off, and not why.
                    self.watch = Watch::Ended;
                    // Its process is kept: one that cannot be reached is not off while that runs.
                    self.turned_on = false;
                }
            }
        }
        self.has_no_still();
    }

    /// oso has no say in it any more, and asks nothing about it at an exit.
    fn is_not_ours(&mut self) {
        (self.turned_on, self.process) = (false, None);
    }

    /// No still comes of an emulator by itself: its live picture is all there is (ADR 0380).
    fn has_no_still(&mut self) {
        if self.id.is_emulator() {
            self.next = None;
        }
    }

    /// Whether the emulator is on, which was asked about.
    pub(super) fn runs(&mut self, runs: bool) {
        self.taking = false;
        if std::mem::take(&mut self.stale) || matches!(self.state, State::Booting(_)) {
            return;
        }
        if !runs {
            self.seems_off();
        } else if !self.may_be_on() {
            self.becomes(State::On(None));
        }
    }

    /// The emulator was asked to shut down: its picture ends with that.
    pub(super) fn goes_off(&mut self) {
        self.becomes(State::GoingOff);
        self.boot = None;
        self.stale = self.taking;
    }

    /// It did not shut down, for `why`.
    pub(super) fn stays_on(&mut self, why: String) {
        self.becomes(State::StillOn(why));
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
        // An emulator that may be on says how it is by its live picture.
        let says = self.id.is_emulator() && self.may_be_on();
        if !matches!(self.state, State::Booting(_) | State::GoingOff) && !self.moving && !says {
            self.next = Some(now);
        }
    }

    /// The person asks for its picture: `g`, `device-open`. A live one that ended is tried again.
    pub(super) fn wanted_again(&mut self, now: Instant) {
        self.ask_again();
        self.fit.again();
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
        self.fit = Fit::default();
        if self.picture.live.is_some() {
            self.next = Some(now + BETWEEN);
        }
        self.has_no_still();
    }

    /// Its live picture is stopped here, at `time`, as the header says it.
    pub(super) fn unwatched(&mut self, time: Option<String>, now: Instant) {
        self.watch = Watch::Idle;
        self.stands(time, now);
    }

    /// When its live picture is asked for in another size, if one waits: only of one that runs, as nobody
    /// takes the wait away once it ended.
    pub(super) fn fits_at(&self) -> Option<Instant> {
        self.fit
            .wakes()
            .filter(|_| matches!(self.watch, Watch::Runs(_)))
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
        self.fold.seen(size, Instant::now());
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

    /// It is on and its live picture runs or is about to, but no frame came or it is not known yet whether it
    /// takes touches.
    pub(super) fn gets_ready(&self) -> bool {
        let on = matches!(self.state, State::On(_)) && self.watch != Watch::Ended;
        on && self.touchable().is_none() && !self.refuses()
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
            Ended::Helper(End::Off) => {
                self.seems_off();
                if matches!(self.state, State::Failed(_)) {
                    self.watch = Watch::Ended;
                    return true;
                }
            }
            Ended::Helper(End::Gone) => self.is_gone(),
            // It went off here before its helper saw it: nothing is missed.
            _ if !self.may_be_on() => {
                self.watch = Watch::Idle;
                return false;
            }
            _ if self.id.is_emulator() => {
                let why = reason(ended).unwrap_or_default();
                self.becomes(State::Failed(format!("No live picture: {why}.")));
                self.watch = Watch::Ended;
                return true;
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
            self.has_no_still();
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

    /// The helper finds none to speak to. That is off, unless it is an emulator of oso's that never showed a
    /// picture and whose process runs: its interface is not there, or not yet.
    fn seems_off(&mut self) {
        let showed = self.moving || self.picture.live.is_some();
        if showed || !still_runs(self.process) {
            self.is_off();
        } else if self.state != State::TurningOn {
            self.becomes(State::Failed(NO_WAY_IN.into()));
        }
    }

    /// It is off, whoever turned it off.
    pub(super) fn is_off(&mut self) {
        self.is_not_ours();
        self.boot = None;
        self.stale = self.taking;
        self.becomes(State::Off);
    }

    fn is_gone(&mut self) {
        self.is_not_ours();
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
            State::On(None) if self.id.is_emulator() => "connecting".into(),
            State::On(None) => DEVICE_STILL.into(),
            State::GoingOff => "shutting down".into(),
            State::StillOn(_) => "still on".into(),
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
            State::GoingOff => vec![one(format!("{name} is shutting down…"))],
            State::StillOn(why) => vec![
                one(format!("{name} is still on.")),
                one(why.clone()),
                Sentence::new(key("g").chain(words("shows it again."))),
            ],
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
