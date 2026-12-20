//! What pages asked the person, as a state of its own (ADR 0206, B4e): the questions that wait
//! for their page, the one open, those whose file is being checked, and how many each page's
//! load asked. Its methods decide; the host opens prompts and answers CEF.
//!
//! Must not depend on: the app, CEF, the editor or the clock; it holds only what was asked,
//! by pages of any id, CEF's in the app and plain numbers in tests.

use std::path::PathBuf;
use std::time::Instant;

use oso_browser::Dialog;

/// The most dialogs, and the most authentications, of one page's load the person is asked;
/// past them, the rest are answered no.
pub(super) const MOST_A_LOAD: u8 = 3;

/// What a page asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app::browser) enum Asked {
    /// A JavaScript dialog, from the frame at `origin`.
    Dialog { dialog: Dialog, origin: String },
    /// A user name and a password, for `host`, which `origin` asks, a proxy's or a site's.
    Auth {
        origin: String,
        host: String,
        realm: String,
        proxy: bool,
    },
    /// A file to upload, or several.
    Files { multiple: bool },
}

/// Where a question is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stage {
    /// Its first prompt: the dialog, the user name, or a file's path.
    Ask,
    /// An authentication's password, after its user name.
    Password { user: String },
    /// Whether to upload `path`, the file a path led to, checked.
    Upload { path: PathBuf },
    /// Whether to choose another file, in a chooser of several.
    Another,
}

/// A page's question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Question<P> {
    pub(super) page: P,
    pub(super) id: u32,
    pub(super) asked: Asked,
    pub(super) stage: Stage,
    /// The files chosen so far, in a chooser.
    pub(super) chosen: Vec<PathBuf>,
}

/// How many dialogs and authentications a page's load asked, and whether the echo area said
/// the rest are refused.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Load {
    dialogs: u8,
    auths: u8,
    said: bool,
}

/// What becomes of a question that came.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Arrival {
    /// It waits for its page to be selected.
    Waits,
    /// It is answered no at once: another of its page's waits or is open, or its load asked
    /// too many; `say` the first time the echo area should say so.
    No { say: bool },
}

/// What becomes of a question whose prompt closed.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Then<P> {
    /// It asks its next prompt.
    Next(Question<P>),
    /// It ends, answered no.
    No(Question<P>),
    /// A chooser ends with the files chosen.
    Files(Question<P>),
}

/// A typed path's check, off the UI thread.
#[derive(Debug)]
struct Check<P> {
    /// Its own number, as one chooser may have several, the ones before given up.
    number: u32,
    /// When it is given up.
    due: Instant,
    question: Question<P>,
}

/// The pages' questions.
#[derive(Debug)]
pub(in crate::app::browser) struct Questions<P> {
    waiting: Vec<Question<P>>,
    /// Those whose typed path is being checked, off the UI thread.
    checking: Vec<Check<P>>,
    /// How many checks began, the last one's number.
    checks: u32,
    loads: Vec<(P, Load)>,
    /// The pages whose last question was answered no for lack of room, and oso said so. Kept
    /// while the page moves: a page changes its own address at will, so one that asks again and
    /// again would have oso say so without end.
    no_room: Vec<P>,
}

impl<P> Default for Questions<P> {
    fn default() -> Self {
        Self {
            waiting: Vec::new(),
            checking: Vec::new(),
            checks: 0,
            loads: Vec::new(),
            no_room: Vec::new(),
        }
    }
}

impl<P: Copy + PartialEq> Questions<P> {
    /// `page` asked `asked`, `id` the question's; `open` is the question open, if any.
    pub(super) fn arrive(
        &mut self,
        page: P,
        id: u32,
        asked: Asked,
        open: Option<&Question<P>>,
    ) -> Arrival {
        let busy = self.all(open).any(|q| q.page == page);
        let quiet = self.no_room.contains(&page);
        let load = self.load(page);
        let spent = match asked {
            Asked::Dialog { .. } => load.dialogs >= MOST_A_LOAD,
            Asked::Auth { .. } => load.auths >= MOST_A_LOAD,
            Asked::Files { .. } => false,
        };
        if spent {
            let say = !load.said && !quiet;
            load.said = true;
            return Arrival::No { say };
        }
        if busy {
            return Arrival::No { say: false };
        }
        self.waiting.push(Question {
            page,
            id,
            asked,
            stage: Stage::Ask,
            chosen: Vec::new(),
        });
        Arrival::Waits
    }

    /// The questions that wait, are checked, or are `open`.
    fn all<'q>(&'q self, open: Option<&'q Question<P>>) -> impl Iterator<Item = &'q Question<P>> {
        let checking = self.checking.iter().map(|check| &check.question);
        self.waiting.iter().chain(checking).chain(open)
    }

    /// Whether a file chooser of `page` has not ended: it waits, its path is checked, or it is
    /// `open`, the question whose prompt was last opened, until what its prompt's close comes to
    /// is done.
    pub(super) fn choosing(&self, page: P, open: Option<&Question<P>>) -> bool {
        (self.all(open)).any(|q| q.page == page && matches!(q.asked, Asked::Files { .. }))
    }

    /// The load of `page`, counted from nothing the first time.
    fn load(&mut self, page: P) -> &mut Load {
        let at = match self.loads.iter().position(|(p, _)| *p == page) {
            Some(at) => at,
            None => {
                self.loads.push((page, Load::default()));
                self.loads.len() - 1
            }
        };
        &mut self.loads[at].1
    }

    /// `question` is answered no, as its float has no room to show its site whole. Returns
    /// whether oso should say so: the first time since a question of the page showed, and each
    /// time the person answered the prompt before it.
    pub(super) fn no_room(&mut self, question: &Question<P>) -> bool {
        let first = !self.no_room.contains(&question.page);
        if first {
            self.no_room.push(question.page);
        }
        first || question.stage != Stage::Ask
    }

    /// A question of `page` shows, its site whole.
    pub(super) fn shown(&mut self, page: P) {
        self.no_room.retain(|p| *p != page);
    }

    /// Counts a dialog or an authentication of `question`'s page as asked, answered or not.
    pub(super) fn count(&mut self, question: &Question<P>) {
        let load = self.load(question.page);
        match question.asked {
            Asked::Dialog { .. } => load.dialogs = load.dialogs.saturating_add(1),
            Asked::Auth { .. } => load.auths = load.auths.saturating_add(1),
            Asked::Files { .. } => {}
        }
    }

    /// The question of `page` that waits, taken to open.
    pub(super) fn take_for(&mut self, page: P) -> Option<Question<P>> {
        let at = self.waiting.iter().position(|q| q.page == page)?;
        Some(self.waiting.remove(at))
    }

    /// `question` waits again, first, as its prompt could not open or its next is due.
    pub(super) fn wait_first(&mut self, question: Question<P>) {
        self.waiting.insert(0, question);
    }

    /// `question`'s typed path is being checked, until `due`. Returns the check's number.
    pub(super) fn check(&mut self, question: Question<P>, due: Instant) -> u32 {
        self.checks = self.checks.wrapping_add(1);
        let number = self.checks;
        self.checking.push(Check {
            number,
            due,
            question,
        });
        number
    }

    /// The question whose check `number` ended, no longer checking; none if it was given up.
    pub(super) fn checked(&mut self, number: u32) -> Option<Question<P>> {
        let at = (self.checking.iter()).position(|check| check.number == number)?;
        Some(self.checking.remove(at).question)
    }

    /// A question whose check takes too long at `now`, given up.
    pub(super) fn late(&mut self, now: Instant) -> Option<Question<P>> {
        let at = self.checking.iter().position(|check| check.due <= now)?;
        Some(self.checking.remove(at).question)
    }

    /// When [`Self::late`] has the next question to give.
    pub(super) fn check_due(&self) -> Option<Instant> {
        self.checking.iter().map(|check| check.due).min()
    }

    /// `page`'s main frame shows another address: its counts start again.
    pub(super) fn page_moved(&mut self, page: P) {
        self.loads.retain(|(p, _)| *p != page);
    }

    /// `page`'s dialogs no longer stand: those that wait go; CEF gave them back.
    pub(super) fn dialogs_reset(&mut self, page: P) {
        let dialog = |q: &Question<P>| q.page == page && matches!(q.asked, Asked::Dialog { .. });
        self.waiting.retain(|q| !dialog(q));
    }

    /// `page`'s chooser no longer stands: it goes; CEF gave it back.
    pub(super) fn chooser_reset(&mut self, page: P) {
        let chooser = |q: &Question<P>| q.page == page && matches!(q.asked, Asked::Files { .. });
        self.waiting.retain(|q| !chooser(q));
        self.checking.retain(|check| !chooser(&check.question));
    }

    /// `page` closed: its questions go; CEF gave them back.
    pub(super) fn page_closed(&mut self, page: P) {
        self.waiting.retain(|q| q.page != page);
        self.checking.retain(|check| check.question.page != page);
        self.shown(page);
        self.loads.retain(|(p, _)| *p != page);
    }
}

impl<P> Question<P> {
    /// What follows this question's prompt answered with yes, or `text`.
    pub(super) fn answered(mut self, text: Option<String>) -> Then<P> {
        match (&self.asked, std::mem::replace(&mut self.stage, Stage::Ask)) {
            (Asked::Auth { .. }, Stage::Ask) => {
                self.stage = Stage::Password {
                    user: text.unwrap_or_default(),
                };
                Then::Next(self)
            }
            (Asked::Files { multiple }, Stage::Upload { path }) => {
                self.chosen.push(path);
                if *multiple {
                    self.stage = Stage::Another;
                    Then::Next(self)
                } else {
                    Then::Files(self)
                }
            }
            (Asked::Files { .. }, Stage::Another) => Then::Next(self),
            (_, stage) => {
                // A dialog, a password, or a path, which the host checks first.
                self.stage = stage;
                Then::Next(self)
            }
        }
    }

    /// What follows this question's prompt closed with no answer: `C-g`, or `n`.
    pub(super) fn dismissed(mut self) -> Then<P> {
        match (&self.asked, &self.stage) {
            (Asked::Files { multiple: true }, Stage::Upload { .. }) => {
                self.stage = Stage::Another;
                Then::Next(self)
            }
            (Asked::Files { .. }, _) if !self.chosen.is_empty() => Then::Files(self),
            _ => Then::No(self),
        }
    }

    /// The checked path's file, `found` if it may be uploaded: the question asks whether to
    /// upload it; else it asks for a path again.
    pub(super) fn path_checked(mut self, found: Option<PathBuf>) -> Question<P> {
        self.stage = match found {
            Some(path) => Stage::Upload { path },
            None => Stage::Ask,
        };
        self
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
