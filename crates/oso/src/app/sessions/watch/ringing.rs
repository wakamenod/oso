//! The sound for what waits for the person (ADR 0358): asked of the clock in `sessions::ringing`, played
//! through the platform, and the two commands that are the person's own, `notify-quiet` and `notify-try`.
//!
//! Must not depend on: how a frame is drawn, or key presses.
//!
//! - It sounds for what waits and can be answered in oso, seen or not, until it is answered.
//! - Whether anybody is there is asked of the system only as a sound is due, on a thread of its own, as
//!   an answer can take longer than a frame. The answer is a yes or a no; the seconds since the last
//!   input stay on that thread, and are not kept, logged or told to anyone.
//! - It plays on a thread of its own too: its start holds that up for hundreds of milliseconds.
//! - A build with the `dev` feature counts what it would play, plays nothing, and takes somebody to be
//!   there without asking the system.

use std::collections::BTreeSet;
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::sound::{display_asleep, since_input};

use super::waiting::To;
use crate::app::{App, UserEvent};
use crate::sessions::ringing::{Ringing, Rules, somebody};
use crate::sessions::tone::{self, Chosen, PHRASES};

/// How long `notify-quiet` is quiet, in minutes, and the longest it takes.
const QUIET: u32 = 60;
const MOST_QUIET: u32 = 24 * 60;

/// The clock, and what its threads do.
#[derive(Debug, Default)]
pub(in crate::app) struct Ringer {
    clock: Ringing,
    rules: Rules,
    /// What waited at the last look.
    waits: BTreeSet<To>,
    /// Whether the system is being asked if anybody is there.
    asking: bool,
    /// Whether a sound plays, on a thread of its own.
    playing: bool,
    /// The sound played last, of [`PHRASES`].
    last: Option<usize>,
    /// How many sounds a dev build would have played.
    #[cfg(feature = "dev")]
    pub(super) played: u32,
}

impl Ringer {
    /// `[sessions.notify]` in force.
    pub(in crate::app) fn set_rules(&mut self, rules: Rules) {
        self.rules = rules;
    }

    /// When it is looked at next: not while the system is asked, whose answer wakes the loop.
    pub(super) fn due(&self) -> Option<Instant> {
        self.clock.due(self.rules).filter(|_| !self.asking)
    }
}

/// Plays the sound of the file `wav` at `volume`, and returns as it ended. Whether it played.
#[cfg(not(feature = "dev"))]
fn play(wav: &[u8], volume: f32) -> bool {
    oso_platform::sound::play(wav, volume)
}

#[cfg(feature = "dev")]
fn play(wav: &[u8], volume: f32) -> bool {
    log::debug!("a sound of {} bytes would play at {volume}", wav.len());
    true
}

/// A number no one can foretell, or 0 if the system gives none: only which sound comes next hangs
/// on it.
fn random() -> u64 {
    let mut bytes = [0; 8];
    if let Err(e) = oso_platform::random::fill(&mut bytes) {
        log::warn!("no random number for the next sound: {e}");
    }
    u64::from_le_bytes(bytes)
}

impl App {
    /// Before the event loop waits: notes what waits, and asks whether anybody is there once a sound is
    /// due.
    pub(super) fn ring(&mut self, now: Instant) {
        if !self.watch.ringer.rules.on() && self.watch.ringer.waits.is_empty() {
            return;
        }
        let waits: BTreeSet<To> = match self.watch.ringer.rules.on() {
            true => self.all_waits().into_iter().map(|wait| wait.key).collect(),
            false => BTreeSet::new(),
        };
        let held = self.dictation_quiet_since().is_err();
        let ringer = &mut self.watch.ringer;
        if waits != ringer.waits {
            let new = waits.difference(&ringer.waits).next().is_some();
            ringer.clock.note(waits.len(), new, now);
            ringer.waits = waits;
        }
        if ringer.asking || !ringer.clock.may_play(ringer.rules, held, now) {
            return;
        }
        let waker = self.waker.clone();
        let spawned = thread::Builder::new()
            .name("oso-somebody-there".into())
            .spawn(move || {
                // A dev build's flows must not hang on who is at the computer.
                let there = cfg!(feature = "dev") || somebody(display_asleep(), since_input());
                waker.send(UserEvent::SomebodyThere(there));
            });
        match spawned {
            Ok(_) => self.watch.ringer.asking = true,
            Err(e) => {
                log::warn!("cannot ask whether anybody is there: {e}");
                self.watch.ringer.clock.hold(now);
            }
        }
    }

    /// The system said whether anybody may be `there`: it plays, if something still waits and nothing
    /// holds it by now.
    pub(in crate::app) fn sound_answered(&mut self, there: bool) {
        self.watch.ringer.asking = false;
        let now = Instant::now();
        let held = !there || self.dictation_quiet_since().is_err();
        let ringer = &mut self.watch.ringer;
        // One that does not play is not tried again before its next beat.
        if ringer.clock.may_play(ringer.rules, held, now) {
            ringer.clock.played(now);
            self.play_sound(false);
        }
    }

    /// Plays the sound once on a thread of its own, as its start can take hundreds of milliseconds;
    /// `tried` as `notify-try` asked for it. While one plays still, it is skipped.
    ///
    /// Nothing waits for the thread: an exit or a restart ends it where it is.
    fn play_sound(&mut self, tried: bool) {
        if self.watch.ringer.playing {
            if tried {
                self.editor.message("The sound still plays");
            }
            return;
        }
        let Rules { tones, .. } = self.watch.ringer.rules;
        // Tried with none chosen, any of them.
        let tones = if tones.is_empty() {
            Chosen::all()
        } else {
            tones
        };
        let next = tones.pick(self.watch.ringer.last, random());
        let Some((at, phrase)) = next.and_then(|at| Some((at, PHRASES.get(at)?))) else {
            return;
        };
        self.watch.ringer.last = Some(at);
        let volume = self.watch.ringer.rules.loud();
        let waker = self.waker.clone();
        let spawned = thread::Builder::new()
            .name("oso-sound".into())
            .spawn(move || {
                let played = play(&tone::wav(phrase), volume);
                waker.send(UserEvent::SoundEnded { tried, played });
            });
        match spawned {
            Ok(_) => {
                self.watch.ringer.playing = true;
                #[cfg(feature = "dev")]
                {
                    self.watch.ringer.played += 1;
                }
                if tried {
                    self.editor
                        .message(format!("Playing the sound `{}`", phrase.name));
                }
            }
            Err(e) => self.sound_failed(tried, &format!("cannot start a thread: {e}")),
        }
    }

    /// The sound ended, or did not play.
    pub(in crate::app) fn sound_ended(&mut self, tried: bool, played: bool) {
        self.watch.ringer.playing = false;
        if !played {
            self.sound_failed(tried, "the system does not play it; only macOS has it");
        }
    }

    /// Says `why` the sound did not play: to the person who tried it, else in the log.
    fn sound_failed(&mut self, tried: bool, why: &str) {
        match tried {
            true => self
                .editor
                .message(format!("The sound did not play: {why}")),
            false => log::warn!("the sound did not play: {why}"),
        }
    }

    /// `notify-quiet`: no sound for `minutes`, or an hour; again, sounds as before.
    pub(super) fn quiet_sound(&mut self, minutes: Option<u32>) {
        let minutes = minutes.unwrap_or(QUIET).clamp(1, MOST_QUIET);
        let time = Duration::from_mins(minutes.into());
        let quiet = (self.watch.ringer.clock).toggle_quiet(time, Instant::now());
        let off = match self.watch.ringer.rules.on() {
            true => "",
            false => "; `[sessions.notify] sound` is \"none\"",
        };
        self.editor.message(match quiet {
            Some(_) => format!("No sound for {minutes} min; `notify-quiet` again ends that{off}"),
            None => format!("Sounds for what waits are on again{off}"),
        });
    }

    /// `notify-try`: the sound once, as set, whatever holds it otherwise.
    pub(super) fn try_sound(&mut self) {
        self.play_sound(true);
    }
}
