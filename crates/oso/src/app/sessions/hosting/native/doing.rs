//! What each native session in a window does now (ADR 0327, ADR 0304), worked out before a frame:
//! the words of the row above its composer, the minutes its header says where its composer does not
//! float, and when the next of either is due. The words are `sessions::native::doing`'s.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - One deadline drives the mark's frames and the seconds. A frame sets it, for what it shows, and
//!   its coming clears it: nothing wakes oso while no window shows them, or while its own is
//!   hidden.
//! - The word each session's row of `*Spaces*` says (ADR 0306) is settled when `watch` asks, before
//!   it draws the list, in a window or not (`watch::doing`).
//! - The mark turns in step with `*Spaces*`', and stands still with it (`[sessions] spinner`). So do
//!   the marks of what runs in a transcript's rows, while the session's turn runs and nothing of it
//!   waits for the person: a call beside one that waits may not have started, which oso cannot
//!   know. Whether one is in view is known once a frame was drawn, and with none they wake nothing.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::window::WindowId;

use super::opencode::Watch;
use super::{Native, NativeSessions, composer};
use crate::app::App;
use crate::app::draw::has_row;
use crate::sessions::list::SPINNER;
use crate::sessions::native::doing::{Doing, End, Piece, what_runs};
use crate::sessions::native::queue::Run;
use crate::sessions::spinner::{Clock, FRAME};
use crate::sessions::worker::SessionKey;

/// The mark of what runs while it does not turn, as `*Spaces*` has it.
const STILL: char = '▶';

/// The pace of what goes on as time passes.
#[derive(Debug, Default)]
pub(super) struct Pace {
    clock: Clock,
    /// The mark's frame, while it turns.
    frame: Option<usize>,
    /// Whether the last frame showed marks of a transcript's rows that turn.
    marks: bool,
    /// When the next frame, second or minute shows.
    due: Option<Instant>,
}

impl Pace {
    /// Before a frame at `now`, in step with `spaces`: what `on_row` says, whether a mark on a row
    /// above a composer turns; whether a session in the last frame's marks still `runs`; and when
    /// the next second or minute is `due`. All stand still, and nothing is due, in a `hidden`
    /// window.
    fn before_frame(
        &mut self,
        spaces: &Clock,
        (on_row, runs): (bool, bool),
        due: Option<Instant>,
        (hidden, now): (bool, Instant),
    ) {
        self.clock.set_spinner(spaces.spins());
        self.clock.in_step(spaces);
        let turns = (on_row || (self.marks && runs)) && !hidden;
        self.frame = turns.then(|| self.clock.frame(now)).flatten();
        self.clock.drawn(turns, false, now);
        // Its frames are shorter than a second, and show each second as it comes.
        self.due = self.clock.due().or(due).filter(|_| !hidden);
    }

    /// After a frame at `now`, with whether it showed marks in transcripts that `turn`.
    fn after_frame(&mut self, turn: bool, now: Instant) {
        self.marks = turn;
        // With nothing else that turned in this frame, the clock starts with the next.
        if turn && self.clock.due().is_none() {
            let next = now + FRAME;
            self.due = Some(self.due.map_or(next, |due| due.min(next)));
        }
    }
}

impl NativeSessions {
    /// What the session does whose transcript is `host`, where the row above its composer says it.
    fn doing(&self, host: BufferId) -> Option<(&Doing, &Native)> {
        let native = self.map.values().find(|native| native.buffer == host)?;
        Some((native.composing.doing.as_ref()?, native))
    }

    /// The words of the row above the composer of `host`'s session in at most `width` cells, if it
    /// says anything.
    pub(in crate::app) fn doing_words(&self, host: BufferId, width: usize) -> Option<Vec<Piece>> {
        let (doing, native) = self.doing(host)?;
        // While a queued message is edited, the key gives that up.
        let cancel = (self.placeholder.as_ref()).and_then(|says| says.keys().cancel.as_deref());
        let stop = cancel.filter(|_| native.composing.queue().editing().is_none());
        Some(doing.words(&self.mark(), stop, width))
    }

    /// The word session `key`'s row of `*Spaces*` says of it, empty between two of them. `None` for
    /// a session that is not native: oso does not know what it does.
    pub(in crate::app) fn word(&self, key: SessionKey) -> Option<String> {
        Some(self.map.get(&key)?.status.word.said().to_string())
    }

    /// Settles each session's word at `now`, where its last one has stayed its time. Whether any
    /// changed.
    pub(in crate::app) fn settle_words(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for native in self.map.values_mut() {
            let status = &mut native.status;
            let compacting = status.compacting.state.under_way();
            changed |= status.word.settle(now, &native.rows, compacting);
        }
        changed
    }

    /// When the first word that waits for the one before it may be said.
    pub(in crate::app) fn words_due(&self) -> Option<Instant> {
        (self.map.values())
            .filter_map(|native| native.status.word.due())
            .min()
    }

    fn mark(&self) -> String {
        let turns = self.pace.frame.map(|frame| SPINNER[frame % SPINNER.len()]);
        turns.unwrap_or(STILL).to_string()
    }

    /// The step of the spinner that the marks of what runs in the transcript `host` show, while they
    /// turn.
    pub(in crate::app) fn turning(&self, host: BufferId) -> Option<u8> {
        let native = self.map.values().find(|native| native.buffer == host)?;
        let turns = native.composing.runs && self.pace.clock.spins();
        turns.then(|| step(self.pace.frame.unwrap_or(0)))
    }

    /// The clock of the marks, which `*Spaces*`' keeps in step with.
    pub(in crate::app) fn doing_clock(&self) -> &Clock {
        &self.pace.clock
    }

    /// When what the last frame said of the sessions next changes as time passes.
    pub(super) fn doing_deadline(&self) -> Option<Instant> {
        self.pace.due
    }
}

/// Where a window says what the session of a transcript does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// On the row above its composer, or above its footer while the person hid that.
    Row,
    /// In its header, as there is no such row: the window is too short for the composer, or text of the
    /// transcript, scrolled up, has it.
    Header,
}

impl Place {
    /// For the transcript `host` of `editor`, if a window carries what is docked under it.
    fn of(editor: &Editor, host: BufferId) -> Option<Self> {
        let carrier: WindowId = editor.dock_carrier(host)?;
        editor.regions(carrier)?;
        Some(if has_row(editor, carrier) {
            Self::Row
        } else {
            Self::Header
        })
    }
}

/// What `native` does at `now`, its process as `run` says it: nothing while a request of its
/// `waits`, whose line says so, and before its first turn.
fn doing(native: &Native, waits: bool, run: Run, now: Instant) -> Option<Doing> {
    if waits {
        return None;
    }
    if native.stream.is_some() && native.opencode.as_ref().is_some_and(Watch::ended) {
        return Some(Doing::Stopping);
    }
    if run == Run::Starting {
        return Some(Doing::Starting);
    }
    if native.interrupt.interrupting() {
        return Some(Doing::Interrupting);
    }
    if let Some(seconds) = native.status.compacting.state.seconds(now) {
        return Some(Doing::Compacting(seconds));
    }
    if native.composing.busy {
        return Some(Doing::Running {
            seconds: ran(native, now).as_secs(),
            what: what_runs(native.rows.under_way()),
            steered: native.rows.steer_waits(),
        });
    }
    (native.rows.newest_end()).map(|ended| Doing::Ended(End::of(ended)))
}

/// The step of the spinner at `frame`.
fn step(frame: usize) -> u8 {
    u8::try_from(frame % SPINNER.len()).unwrap_or(0)
}

/// Whether the calls of `native` that have no result yet run, as far as oso can know: its turn is
/// under way, not being interrupted or compacting, and no request of its `waits`.
fn runs(native: &Native, waits: bool, run: Run) -> bool {
    !waits
        && run == Run::Running
        && native.composing.busy
        && !native.interrupt.interrupting()
        && !native.status.compacting.state.under_way()
}

/// How long `native`'s turn under way has run at `now`.
fn ran(native: &Native, now: Instant) -> Duration {
    (native.composing.turn_since)
        .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
}

/// When `doing`, which `native` does at `now`, says another second, or with `every` 60 another
/// minute.
fn next_of(native: &Native, doing: &Doing, every: u64, now: Instant) -> Option<Instant> {
    match doing {
        Doing::Compacting(_) => native.status.compacting.state.due(now),
        Doing::Running { .. } => {
            let ran = ran(native, now);
            let whole = Duration::from_secs(ran.as_secs() / every * every);
            Some(now + Duration::from_secs(every).saturating_sub(ran.saturating_sub(whole)))
        }
        _ => None,
    }
}

impl App {
    /// Works out what each native session in a window does, before a frame, and writes the header
    /// of one whose words changed there.
    pub(in crate::app) fn note_doing(&mut self) {
        let now = Instant::now();
        let hidden = self.watch.out_of_sight();
        let spaces = self.watch.clock();
        let natives = &mut self.hosting.natives;
        let (attaching, asks) = (&natives.resuming.attaching, &natives.permissions);
        let (mut turns, mut due, mut headers) = ((false, false), None::<Instant>, Vec::new());
        for (key, native) in &mut natives.map {
            let place = Place::of(&self.editor, native.buffer);
            let run = composer::run_of(native, attaching.awaits(*key));
            let waits = asks.waits(*key);
            let said = place.and_then(|_| doing(native, waits, run, now));
            native.composing.runs = runs(native, waits, run);
            turns.1 |= native.composing.runs;
            let minutes = match (place, &said) {
                (Some(Place::Header), Some(Doing::Running { seconds, .. })) => Some(seconds / 60),
                _ => None,
            };
            if let Some(said) = &said {
                let on_row = place == Some(Place::Row);
                turns.0 |= on_row && said.moves();
                let next = match (on_row, minutes) {
                    (true, _) => next_of(native, said, 1, now),
                    (_, Some(_)) => next_of(native, said, 60, now),
                    _ => None,
                };
                due = due.into_iter().chain(next).min();
            }
            native.composing.doing = said.filter(|_| place == Some(Place::Row));
            if native.status.working != minutes {
                native.status.working = minutes;
                headers.push(*key);
            }
        }
        (natives.pace).before_frame(spaces, turns, due, (hidden, now));
        for key in headers {
            self.write_native_note(key);
        }
    }

    /// After a frame, with whether it showed marks in transcripts that `turn`: the next step is due
    /// if it did and oso's window is in sight.
    pub(in crate::app) fn marks_drawn(&mut self, turn: bool) {
        let turn = turn && !self.watch.out_of_sight();
        (self.hosting.natives.pace).after_frame(turn, Instant::now());
    }

    /// What a window says of a session changes at `now`: it is drawn again, once.
    pub(super) fn doing_due(&mut self, now: Instant) {
        let due = &mut self.hosting.natives.pace.due;
        if due.is_some_and(|due| now >= due) {
            *due = None;
            self.request_redraw();
        }
    }

    /// The minutes native session `key`'s header says its turn has run, where no row above its
    /// composer says it.
    pub(super) fn working_note(&self, key: SessionKey) -> Option<String> {
        let native = self.hosting.natives.map.get(&key)?;
        native.status.working.map(working)
    }
}

/// What a header says of a turn that ran `minutes` whole ones.
fn working(minutes: u64) -> String {
    match minutes {
        0 => "working".to_owned(),
        minutes => format!("working {minutes}m"),
    }
}

#[cfg(test)]
impl NativeSessions {
    /// The same, the session whose transcript is `host` doing `doing`, its mark's first frame shown
    /// and its turn's stop key bound as by default.
    pub(in crate::app) fn does(mut self, host: BufferId, doing: Doing) -> Self {
        for native in (self.map.values_mut()).filter(|native| native.buffer == host) {
            native.composing.doing = Some(doing.clone());
        }
        if let Some(says) = self.placeholder.as_mut() {
            says.bind_cancel("C-c C-k");
        }
        self.pace.frame = Some(0);
        self
    }
}

#[cfg(test)]
mod tests;
