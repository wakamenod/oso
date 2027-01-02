//! Files that a program in a terminal asks oso to open, as `oso FILE` typed there does (ADR 0394):
//! the socket, on while oso has a terminal, which terminal the program has in front, and the
//! opening.
//!
//! Must not depend on: the words on the socket, or how it is judged who may ask: the channel's side
//! does both.
//!
//! - The files open in the window beside the terminal's, as a `file:` link's do, so that the
//!   terminal stays in view. That window takes the keyboard only if the person is in that
//!   terminal, no prompt is open, and they do not type on: no key came since the program started,
//!   as the RET that started it came before, or none for [`QUIET`]. Else the files open unseen,
//!   and the echo area says so.
//! - Opening runs nothing (security.md, T1).

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant, SystemTime};

use oso_core::buffer::{Buffer, BufferId};

use super::super::{App, UserEvent, Waker};
use super::waits::Wait;
use crate::channel::edit::{self, Opened, Waiting, wire::Request};
use crate::channel::{self, Channel};
use crate::git::printable;

/// How long no key may have come, so that none on its way lands in the file.
const QUIET: Duration = Duration::from_millis(300);
/// How long after the person's key in a hosted session's terminal a program there may still ask: its
/// hooks and tools may have the terminal too, and ask for what nobody wants to see.
const PRESSED: Duration = Duration::from_secs(10);
/// How long the socket's thread waits for the terminals' threads, and for the UI thread.
const TOLD_WITHIN: Duration = Duration::from_secs(1);
const OPENED_WITHIN: Duration = Duration::from_secs(3);
/// The most characters of a path that the echo area shows.
pub(super) const MAX_SHOWN: usize = 200;

/// Whether a request is still wanted: one that its thread gave up, as the UI thread was held up, is
/// never carried out later, when the person may have asked again.
#[derive(Debug, Clone, Default)]
pub(crate) struct Claim(Arc<AtomicU8>);

impl Claim {
    const TAKEN: u8 = 1;
    const GIVEN_UP: u8 = 2;

    /// The first of the two to say so has its way.
    fn says(&self, what: u8) -> bool {
        (self
            .0
            .compare_exchange(0, what, Ordering::AcqRel, Ordering::Acquire))
        .is_ok()
    }
}

/// What the socket's threads ask of the UI thread.
#[derive(Debug)]
pub(crate) enum Asks {
    /// Which terminal has a process group in the foreground: each tells for itself.
    Front(mpsc::Sender<(BufferId, u32)>),
    /// The files to open for a program in a terminal.
    Open {
        terminal: BufferId,
        asked: Request,
        started: SystemTime,
        anyway: bool,
        claim: Claim,
        reply: mpsc::Sender<Opened>,
    },
    /// A program that waited went.
    Gone,
}

/// The socket, while oso has a terminal.
#[derive(Debug, Default)]
pub(in crate::app) enum Socket {
    #[default]
    Off,
    Starting,
    On(#[expect(dead_code, reason = "held: it listens until it is dropped")] Channel),
    /// It could not start: not tried again until oso had no terminal.
    Failed,
}

/// The UI thread as the socket's threads reach it.
struct Ui(Mutex<Waker>);

impl Ui {
    fn send(&self, asks: Asks) -> bool {
        (self.0.lock().unwrap_or_else(PoisonError::into_inner)).send(UserEvent::Edit(asks))
    }
}

impl edit::Host<BufferId> for Ui {
    fn in_front(&self, group: u32) -> Option<BufferId> {
        let (tell, told) = mpsc::channel();
        if !self.send(Asks::Front(tell)) {
            return None;
        }
        let until = Instant::now() + TOLD_WITHIN;
        // It ends once each terminal has told, or went.
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match told.recv_timeout(left) {
                Ok((terminal, front)) if front == group => return Some(terminal),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        None
    }

    fn went(&self) {
        self.send(Asks::Gone);
    }

    fn open(
        &self,
        terminal: &BufferId,
        asked: &Request,
        started: SystemTime,
        anyway: bool,
    ) -> Opened {
        let (reply, replied) = mpsc::channel();
        let claim = Claim::default();
        let asks = Asks::Open {
            terminal: *terminal,
            asked: asked.clone(),
            started,
            anyway,
            claim: claim.clone(),
            reply,
        };
        if !self.send(asks) {
            return Opened::Gone;
        }
        match replied.recv_timeout(OPENED_WITHIN) {
            Ok(opened) => opened,
            Err(_) if claim.says(Claim::GIVEN_UP) => Opened::Gone,
            // It is opening them this moment.
            Err(_) => replied.recv_timeout(OPENED_WITHIN).unwrap_or(Opened::Gone),
        }
    }
}

/// What to do with files asked for.
#[derive(Debug, PartialEq, Eq)]
enum Turn {
    /// Open them and give their window the keyboard.
    Select,
    /// Open them and leave the person where they are.
    Behind,
    Wait,
}

/// How long ago a program that started at `started` did, where the system says it finely enough: on
/// Linux it can be a second off.
fn since(started: SystemTime) -> Option<Duration> {
    if cfg!(target_os = "linux") {
        return None;
    }
    SystemTime::now().duration_since(started).ok()
}

/// Whether the person, whose last key was `quiet` ago, types on while the program starts that did so
/// `since_start` ago: a key came after that, and just now. Not known when it started, each key just
/// now counts.
fn types_on(quiet: Option<Duration>, since_start: Option<Duration>) -> bool {
    quiet.is_some_and(|quiet| quiet < QUIET && since_start.is_none_or(|since| quiet < since))
}

/// The turn for a program in a terminal the person is in or not (`there`), while they are `busy`
/// with a prompt or type on.
fn turn(there: bool, busy: bool, anyway: bool) -> Turn {
    match (there, busy, anyway) {
        (true, false, _) => Turn::Select,
        (true, true, false) => Turn::Wait,
        (false, ..) | (true, true, true) => Turn::Behind,
    }
}

/// Whether a program in a hosted session's terminal asks for the person, who is `there` and typed
/// `quiet` ago, as their key has the session open an editor.
fn key_just_pressed(there: bool, quiet: Option<Duration>, at_terminal: bool) -> bool {
    there && at_terminal && quiet.is_some_and(|quiet| quiet <= PRESSED)
}

impl App {
    /// Opens files for a program that waits until the person is done with them: in the terminal's own
    /// place if the person is there, where a long check may have run since they typed, so that the
    /// quiet counts and not when the program started.
    fn wait_for_program(
        &mut self,
        terminal: BufferId,
        asked: Request,
        there: bool,
        quiet: Option<Duration>,
        anyway: bool,
    ) -> Opened {
        if self.terminal_waits(terminal) {
            return Opened::Gone;
        }
        let show = match turn(there, self.person_busy() || types_on(quiet, None), anyway) {
            Turn::Wait => return Opened::NotYet,
            // One who gave up is not asked again and again by a script that tries anew.
            Turn::Select => !self.terminals.gave_up.contains(&terminal),
            Turn::Behind => false,
        };
        let (ends, ended) = mpsc::channel();
        let program = Arc::new(());
        let wait = Wait::of(terminal, there, ends, Arc::downgrade(&program));
        if self.begin_wait(wait, asked.files, show) {
            Opened::Waits(Waiting { ended, program })
        } else {
            Opened::Gone
        }
    }

    /// After each event: the socket on while oso has a terminal.
    pub(in crate::app) fn sync_edit_socket(&mut self) {
        let needed = cfg!(unix) && !self.terminals.map.is_empty();
        match (&self.terminals.edit_socket, needed) {
            (Socket::Off, true) => self.start_edit_socket(),
            // One that starts is let go once it has.
            (Socket::On(_) | Socket::Failed, false) => self.terminals.edit_socket = Socket::Off,
            _ => {}
        }
    }

    fn start_edit_socket(&mut self) {
        let waker = self.waker.clone();
        let ui = Ui(Mutex::new(self.waker.clone()));
        let spawned = std::thread::Builder::new()
            .name("oso-edit-socket-start".into())
            .spawn(move || waker.send(UserEvent::EditSocketStarted(channel::start_edit(ui))));
        self.terminals.edit_socket = match spawned {
            Ok(_) => Socket::Starting,
            Err(e) => {
                log::warn!("the edit socket: cannot start its thread: {e}");
                Socket::Failed
            }
        };
    }

    /// The socket started, or could not: then `oso FILE` in a terminal starts an oso of its own.
    pub(in crate::app) fn edit_socket_started(&mut self, started: std::io::Result<Channel>) {
        self.terminals.edit_socket = match started {
            Ok(socket) => Socket::On(socket),
            Err(e) => {
                log::warn!("the edit socket did not start: {e}");
                Socket::Failed
            }
        };
        self.sync_edit_socket();
    }

    /// Takes in what the socket's threads ask.
    pub(in crate::app) fn edit_asked(&mut self, asks: Asks) {
        match asks {
            Asks::Gone => self.waited_gone(),
            Asks::Front(tell) => {
                for (buffer, hosted) in self.terminals.map.iter() {
                    let Some(terminal) = &hosted.terminal else {
                        continue;
                    };
                    let tell = tell.clone();
                    terminal.ask_foreground(Box::new(move |group| {
                        if let Some(group) = group {
                            let _ = tell.send((buffer, group));
                        }
                    }));
                }
            }
            Asks::Open {
                terminal,
                asked,
                started,
                anyway,
                claim,
                reply,
            } => {
                if !claim.says(Claim::TAKEN) {
                    return;
                }
                let _ = reply.send(self.open_for_program(terminal, asked, started, anyway));
            }
        }
    }

    fn open_for_program(
        &mut self,
        terminal: BufferId,
        asked: Request,
        started: SystemTime,
        anyway: bool,
    ) -> Opened {
        if self.terminals.map.get(terminal).is_none() {
            return Opened::Gone;
        }
        let there = self.editor.current().0.buffer() == terminal;
        let quiet = self.agent_person_typed().map(|typed| typed.elapsed());
        let session = (self.editor.buffer(terminal)).is_some_and(Buffer::hosts_session);
        if session && !key_just_pressed(there, quiet, asked.at_terminal) {
            let name = (self.editor.buffer(terminal)).map_or("", |buffer| buffer.name());
            let said = format!("{name} asked for a file too late: press its key again");
            self.editor.message(said);
            self.request_redraw();
            return Opened::TooLate;
        }
        if asked.waits {
            return self.wait_for_program(terminal, asked, there, quiet, anyway);
        }
        let files = asked.files;
        let typing = types_on(quiet, since(started));
        let select = match turn(there, self.person_busy() || typing, anyway) {
            Turn::Wait => return Opened::NotYet,
            Turn::Select => true,
            Turn::Behind => false,
        };
        if select {
            self.select_window_beside();
        } else {
            let first = files.first().map_or_else(String::new, |file| {
                printable(&file.path.to_string_lossy(), MAX_SHOWN)
            });
            let name = (self.editor.buffer(terminal)).map_or("", |buffer| buffer.name());
            // As `C-x C-f`, this leaves no path in `*Messages*`, which agents read: a path may
            // itself be a secret.
            let said = format!("{name} opened {first}: C-x b shows it");
            self.editor.echo_withheld_text(said);
        }
        let files = (files.into_iter())
            .map(|file| (file.path, file.place))
            .collect();
        self.open_named(files, select);
        Opened::Yes
    }
}

#[cfg(test)]
mod tests {
    use super::{Claim, PRESSED, QUIET, Turn, key_just_pressed, turn, types_on};
    use std::time::Duration;

    #[test]
    fn a_request_given_up_is_not_carried_out_and_one_taken_is_not_given_up() {
        let claim = Claim::default();
        assert!(claim.clone().says(Claim::GIVEN_UP));
        assert!(!claim.says(Claim::TAKEN));
        let claim = Claim::default();
        assert!(claim.clone().says(Claim::TAKEN));
        assert!(!claim.says(Claim::GIVEN_UP));
    }

    #[test]
    fn in_a_sessions_terminal_only_a_key_just_pressed_there_opens_a_file() {
        assert!(key_just_pressed(true, Some(PRESSED), true));
        let late = PRESSED + Duration::from_millis(1);
        for (there, quiet, at_terminal) in [
            (false, Some(QUIET), true),
            (true, None, true),
            (true, Some(late), true),
            (true, Some(QUIET), false),
        ] {
            assert!(!key_just_pressed(there, quiet, at_terminal));
        }
    }

    #[test]
    fn a_file_takes_the_keyboard_only_from_a_person_who_waits_in_that_terminal() {
        assert_eq!(turn(true, false, false), Turn::Select);
        assert_eq!(turn(true, true, false), Turn::Wait);
        assert_eq!(turn(true, true, true), Turn::Behind, "after the wait");
        for (busy, anyway) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(turn(false, busy, anyway), Turn::Behind, "elsewhere");
        }
    }

    #[test]
    fn the_key_that_started_the_program_is_no_typing_on_and_a_later_one_is() {
        let ms = |ms| Some(Duration::from_millis(ms));
        // RET 60 ms ago, and the program 50 ms ago: nobody waits for a pause.
        assert!(!types_on(ms(60), ms(50)));
        // A key after it, until it was quiet for long enough.
        assert!(types_on(ms(40), ms(50)));
        assert!(types_on(ms(299), ms(900)));
        assert!(!types_on(ms(300), ms(900)));
        // Where the system does not say when it started, only the quiet counts.
        assert!(types_on(ms(60), None));
        assert!(!types_on(ms(300), None));
        assert!(!types_on(None, ms(50)), "no key yet");
    }
}
