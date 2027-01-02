//! The histories of the prompts that are kept over a quit (ADR 0395), in the app: what the
//! editor hands over as the person answers, what of it is kept (`kept`), whether a place is
//! there (`places`), and the file, which `oso-input-history`, a thread of its own, reads and
//! writes by the rules of `stamped`.
//!
//! Must not depend on: key presses or how a frame is drawn. The UI thread reads no disk, and
//! waits only at an exit or a restart's start (`flush_records`).
//!
//! - The file is read once, after the first event, and its answers go behind those the editor
//!   has, which a restart may have carried. Another instance's later ones show at the next
//!   start.
//! - Only answers given in this instance are written: carried ones were written by the one
//!   before.
//! - A Place is written once something was found there.
//! - Nothing of an answer reaches a log or a message of oso's.

mod kept;
mod places;

use std::collections::VecDeque;
use std::fmt;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use oso_core::editor::Editor;
use oso_core::minibuffer::{HISTORY_LENGTH, RecordedAnswer};

use super::agent::sites::INPUT_HISTORY;
use super::stamped::{self, Event, Kept, MAX_STAMP, Place, Store, Told};
use super::{App, UserEvent};
use kept::Holds;
use places::Look;

/// The most places that wait to be looked for. Past it, a place is not kept.
const MAX_PLACES: usize = 100;

/// How long an exit waits for the places to be looked for.
const PLACES_WAIT: Duration = Duration::from_millis(300);

/// What the thread of the file did.
pub(crate) type InputHistoryEvent = Event<Answer>;

/// An answer as the file keeps it: its history's name, its text, and when it was given.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Answer {
    history: Box<str>,
    text: Box<str>,
    at: u64,
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answer")
            .field("bytes", &self.text.len())
            .field("at", &self.at)
            .finish()
    }
}

impl stamped::Entry for Answer {
    const STORE: Store = Store {
        called: "input history",
        names: &INPUT_HISTORY,
        lock: "input-history.lock",
        thread: "oso-input-history",
        version: 1,
        keys: ("history", "text"),
        repeats: false,
        // Room for every history kept, and some two hundred projects' own.
        bounds: (HISTORY_LENGTH, 256),
        max_bytes: 1024 * 1024,
    };

    fn new(history: &str, text: &str, at: u64) -> Self {
        Self {
            history: history.into(),
            text: text.into(),
            at,
        }
    }

    fn group(&self) -> &str {
        &self.history
    }

    fn text(&self) -> &str {
        &self.text
    }

    fn at(&self) -> u64 {
        self.at
    }

    fn kept(&self) -> bool {
        self.at <= MAX_STAMP && kept::may_be_kept(&self.history, &self.text)
    }
}

/// The answers kept, and what keeps them.
#[derive(Default)]
pub(in crate::app) struct Answers {
    kept: Kept<Answer>,
    /// What the file held went to the editor, or a clear came first.
    given: bool,
    /// The places looked for, by number, in the order they were given.
    places: VecDeque<(u64, RecordedAnswer)>,
    next: u64,
    looks: Option<Sender<Look>>,
}

/// What becomes of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Judged {
    /// It is in the history that is kept.
    Kept,
    /// It is, once something is found at the place it names.
    Place,
    /// It stays in memory only.
    Left,
}

impl Answers {
    /// Keeps `answer` if its history is kept and it may be, but for a place, which is looked for
    /// first.
    fn judge(&mut self, editor: &Editor, answer: &RecordedAnswer) -> Judged {
        let RecordedAnswer {
            history,
            text,
            listed,
        } = answer;
        if !kept::may_be_kept(history, text) {
            return Judged::Left;
        }
        // A buffer that is gone, as after `C-x k`, is not worth its line, and a page's name holds
        // its site's.
        let ordinary_buffer = || {
            (editor.buffers()).any(|(_, buffer)| {
                buffer.name() == text && !buffer.is_secret() && !buffer.is_page()
            })
        };
        let keeps = match kept::holds(history) {
            None => false,
            Some(Holds::Place) => return Judged::Place,
            Some(Holds::Buffer) if kept::reads_as_path(text) => {
                return if *listed { Judged::Place } else { Judged::Left };
            }
            Some(Holds::Buffer) => *listed && ordinary_buffer(),
            Some(Holds::Row) => *listed,
            Some(Holds::Words) => true,
        };
        if !keeps {
            return Judged::Left;
        }
        self.kept.note(history, text);
        Judged::Kept
    }

    /// Whether something is at the place of the answer `id`: it is kept if so, unless a clear
    /// came since.
    fn looked(&mut self, id: u64, there: bool) {
        let Some(at) = (self.places.iter()).position(|(waiting, _)| *waiting == id) else {
            return;
        };
        if let Some((_, answer)) = self.places.remove(at)
            && there
        {
            self.kept.note(&answer.history, &answer.text);
        }
    }

    /// A clear came: the places still looked for are not kept, and what the file held goes to
    /// the editor no more.
    fn forget(&mut self) {
        self.places.clear();
        self.given = true;
    }

    /// Gives the editor what the file held, once.
    fn give(&mut self, editor: &mut Editor) {
        if std::mem::replace(&mut self.given, true) {
            return;
        }
        for (history, texts) in self.kept.history().by_group() {
            editor.carry_history(&history, texts.into_iter().map(String::from));
        }
    }
}

impl App {
    fn input_place(&self) -> Place<Answer> {
        let state = self.hosting.directory.as_ref();
        Place {
            directory: state.map(|state| state.join(INPUT_HISTORY.directory)),
            waker: self.waker.clone(),
            event: UserEvent::InputHistory,
        }
    }

    /// After an event: asks for the file once, takes what the person answered, and hands the
    /// history to the thread if it changed. A clear goes first.
    pub(in crate::app) fn sync_input_history(&mut self) {
        if self.editor.take_histories_cleared() {
            self.clear_input_history();
        }
        for answer in self.editor.take_recorded_answers() {
            if self.answers.judge(&self.editor, &answer) == Judged::Place {
                self.look_for_answer(answer);
            }
        }
        if self.answers.kept.waits() {
            let place = self.input_place();
            self.answers.kept.sync(place);
        }
    }

    /// Has the place `answer` names looked for, off the UI thread.
    fn look_for_answer(&mut self, answer: RecordedAnswer) {
        let Some(path) = kept::place(&answer.history, &answer.text, self.editor.home()) else {
            return;
        };
        // With no directory there is no file, and the disk is left alone.
        if self.hosting.directory.is_none() || self.answers.places.len() >= MAX_PLACES {
            return;
        }
        if self.answers.looks.is_none() {
            let waker = self.waker.clone();
            let started = places::start(move |id, there| {
                let _ = waker.send(UserEvent::InputPlace(id, there));
            });
            match started {
                Ok(looks) => self.answers.looks = Some(looks),
                Err(e) => return log::warn!("the places named at prompts will not be kept: {e}"),
            }
        }
        let id = self.answers.next;
        self.answers.next += 1;
        let asked = (self.answers.looks.as_ref())
            .is_some_and(|looks| looks.send(Look::Place(id, path, Instant::now())).is_ok());
        if asked {
            self.answers.places.push_back((id, answer));
        }
    }

    /// Whether something is at the place of the answer `id`.
    pub(in crate::app) fn input_place_looked(&mut self, id: u64, there: bool) {
        self.answers.looked(id, there);
    }

    /// `input-history-clear`, which emptied the editor's: takes every answer out of the file,
    /// which other instances' next writes follow, and those on their way there.
    fn clear_input_history(&mut self) {
        self.answers.forget();
        let place = self.input_place();
        let told = self.answers.kept.clear(place);
        self.tell_of_input_history(told);
    }

    /// The thread of the file did something.
    pub(in crate::app) fn input_history_event(&mut self, event: InputHistoryEvent) {
        let (known, told) = self.answers.kept.took(event);
        if known {
            self.answers.give(&mut self.editor);
        }
        self.tell_of_input_history(told);
    }

    fn tell_of_input_history(&mut self, told: Option<Told>) {
        match told {
            Some(Told::Cleared(_)) => self.editor.message("Cleared the history of every prompt"),
            Some(Told::Error(why)) => self.editor.error(why),
            None => {}
        }
    }

    /// Has what waits written, the places it can look for in time among it, within `left` in
    /// all: before the process goes, or a restart's new instance reads the file.
    pub(in crate::app) fn flush_input_history(&mut self, left: Duration) {
        let started = Instant::now();
        self.sync_input_history();
        if !self.answers.places.is_empty()
            && let Some(looks) = &self.answers.looks
        {
            let (found, answers) = mpsc::channel();
            let _ = looks.send(Look::Now(found));
            let wait = left.min(PLACES_WAIT);
            while let Ok((id, there)) = answers.recv_timeout(wait.saturating_sub(started.elapsed()))
            {
                self.input_place_looked(id, there);
            }
            self.sync_input_history();
        }
        let written = self.answers.kept.flush();
        let left = left.saturating_sub(started.elapsed());
        if written.is_some_and(|written| written.recv_timeout(left) != Ok(true)) {
            log::warn!("the input history was not written in time");
        }
    }
}

#[cfg(test)]
mod tests;
