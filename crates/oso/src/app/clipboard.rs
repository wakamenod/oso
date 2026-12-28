//! The OS clipboard: handing what a kill took to the clipboard's threads, and a yank the
//! answer to its read (ADR 0074). A secret copy, a kill the editor marks secret, asks the
//! clipboard to clear it after [`SECRET_CLEAR_AFTER`] if it still holds it, and an exit waits a
//! moment for that to be done at once (ADR 0283).
//!
//! Must not depend on: key presses or how a frame is drawn. The clipboard is read and
//! written on its own threads, never here, and the text a kill took is joined there too.

use std::time::{Duration, Instant};

use oso_core::command::Effects;
use oso_core::kill::{self, Fingerprint, FromClipboard};
use oso_core::rope::Rope;
use oso_platform::clipboard::{self, Clipboard, Contents, Event, ImageContents, Source};

use super::shell::{Loop, Waker};
use super::{App, UserEvent};

/// What the clipboard's threads report, in the editor's terms.
#[derive(Debug)]
pub enum ClipboardEvent {
    /// The entry `id` reached the clipboard as text with this fingerprint.
    Written { id: u64, fingerprint: Fingerprint },
    /// The answer to a read.
    Read(FromClipboard),
    /// The answer to an image read, for `session-yank-image` (ADR 0142).
    Image(ImageContents),
    /// Whether the clipboard carries the type asked about, or `None` with no answer, for a
    /// held `M-v` (ADR 0175).
    HasType(Option<bool>),
    /// A read did not return, and the clipboard was started anew.
    NotAnswering,
    /// What became of the clear the write `id` asked for: `cleared` if the clipboard still held
    /// it and was emptied (ADR 0283).
    Cleared { id: u64, cleared: bool },
}

/// How long a secret copy stays on the clipboard, if nothing is copied after it (ADR 0283), as
/// `pass` clears its own.
pub(super) const SECRET_CLEAR_AFTER: Duration = Duration::from_secs(45);

/// How long an exit waits for a secret copy to be cleared from the clipboard.
const EXIT_CLEAR_WAIT: Duration = Duration::from_millis(200);

/// A secret copy on the clipboard whose clear has not answered yet, and an exit that waits
/// for it (ADR 0283).
#[derive(Debug, Default)]
pub(super) struct SecretCopy {
    /// The last write handed to the clipboard, if it was secret and its clear has not answered.
    id: Option<u64>,
    /// When an exit that waits for the clear goes on without its answer.
    exit_held: Option<Instant>,
}

/// What an exit does about a secret copy.
#[derive(Debug, PartialEq, Eq)]
enum Hold {
    /// Go: no secret copy is waiting, or the wait is over.
    Go,
    /// Ask the clipboard to clear the write `id` now, and wait.
    Ask(u64),
    /// Wait for the answer.
    Wait,
}

impl SecretCopy {
    /// The write `id` was handed to the clipboard, secret or not. A newer write takes the
    /// place of the one before, whose clear no longer matters.
    fn handed(&mut self, id: u64, secret: bool) {
        self.id = secret.then_some(id);
    }

    /// The clear for the write `id` answered. Whether it is the one an exit waits on.
    fn answered(&mut self, id: u64) -> bool {
        let waited = self.id == Some(id);
        if waited {
            self.id = None;
        }
        waited && self.exit_held.is_some()
    }

    /// Whether an exit at `now` waits: it asks for the clear the first time, and waits at most
    /// [`EXIT_CLEAR_WAIT`] for its answer.
    fn hold_exit(&mut self, now: Instant) -> Hold {
        let Some(id) = self.id else {
            self.exit_held = None;
            return Hold::Go;
        };
        match self.exit_held {
            None => {
                self.exit_held = Some(now + EXIT_CLEAR_WAIT);
                Hold::Ask(id)
            }
            Some(until) if now < until => Hold::Wait,
            Some(_) => {
                log::warn!("leaving before the clipboard answered: a secret copy may stay on it");
                *self = Self::default();
                Hold::Go
            }
        }
    }
}

/// Starts the clipboard's threads over `source`, reporting through `waker`. Text from
/// another app is built into a rope there, off the UI thread. With no threads, kills
/// stay in the ring, and a yank finds nothing on the clipboard.
pub(super) fn start(source: Source, waker: Waker) -> Option<Clipboard> {
    let report = move |event| {
        let event = match event {
            Event::Written {
                id,
                fingerprint: of,
            } => ClipboardEvent::Written {
                id,
                fingerprint: fingerprint(of),
            },
            Event::Read(contents) => ClipboardEvent::Read(answer(contents)),
            Event::Image(contents) => ClipboardEvent::Image(contents),
            Event::HasType(present) => ClipboardEvent::HasType(present),
            Event::NotAnswering => ClipboardEvent::NotAnswering,
            Event::Cleared { id, cleared } => ClipboardEvent::Cleared { id, cleared },
        };
        waker.send(UserEvent::Clipboard(event));
    };
    match Clipboard::start(source, kill::MAX_CLIPBOARD, report) {
        Ok(clipboard) => Some(clipboard),
        Err(e) => {
            log::error!("cannot start the clipboard: {e}");
            None
        }
    }
}

/// The editor's form of a fingerprint.
fn fingerprint(of: clipboard::Fingerprint) -> Fingerprint {
    Fingerprint {
        len: of.len,
        hash: of.hash,
    }
}

/// The editor's form of what the clipboard held.
fn answer(contents: Contents) -> FromClipboard {
    match contents {
        Contents::Own => FromClipboard::Own,
        Contents::Text {
            text,
            concealed,
            fingerprint: of,
        } => FromClipboard::Text {
            text: Rope::from(text.as_str()),
            concealed,
            fingerprint: fingerprint(of),
        },
        Contents::Nothing => FromClipboard::Nothing,
        Contents::TooLarge => FromClipboard::TooLarge,
        Contents::NoAnswer => FromClipboard::NoAnswer,
    }
}

/// Whether a yank may read `clipboard`: always for the person's own keys, and for input
/// from the dev socket only from a clipboard in memory, so that no client reads the
/// person's clipboard through oso (ADR 0074).
pub(super) fn may_read(from_socket: bool, in_memory: bool) -> bool {
    !from_socket || in_memory
}

#[cfg(feature = "dev")]
pub(super) fn is_memory(clipboard: &Clipboard) -> bool {
    clipboard.memory().is_some()
}

#[cfg(not(feature = "dev"))]
pub(super) fn is_memory(_: &Clipboard) -> bool {
    false
}

impl App {
    /// Hands the clipboard what a command killed, and starts a read a yank waits for. Returns
    /// what a yank did that was answered at once: with no clipboard, or for input from the dev
    /// socket, which never reads the system's.
    pub(super) fn sync_clipboard(&mut self) -> Effects {
        let mut effects = self.sync_yank();
        // An `M-v` held while a dictation's text is due waits for the clipboard too, and what it
        // lets through may yank again (ADR 0175).
        while let Some(more) = self.sync_paste_check() {
            effects = effects.union(more).union(self.sync_yank());
        }
        effects
    }

    /// The yanks' part of [`Self::sync_clipboard`].
    fn sync_yank(&mut self) -> Effects {
        self.write_clipboard();
        let mut effects = Effects::default();
        while let Some(from_socket) = self.dispatcher.take_clipboard_request() {
            let most = self.dispatcher.clipboard_bound();
            match &self.clipboard {
                Some(clipboard) if may_read(from_socket, is_memory(clipboard)) => {
                    clipboard.read_at_most(most);
                    break;
                }
                _ => {
                    let more = self
                        .dispatcher
                        .clipboard_answered(&mut self.editor, &FromClipboard::Nothing);
                    effects = effects.union(more);
                    self.write_clipboard();
                }
            }
        }
        effects
    }

    /// Hands the clipboard the newest kill, if a command has killed since. A secret one is
    /// cleared from it after [`SECRET_CLEAR_AFTER`] if it still holds it (ADR 0283).
    pub(super) fn write_clipboard(&mut self) {
        let write = self.editor.take_clipboard_write();
        if let (Some(write), Some(clipboard)) = (write, &self.clipboard) {
            let (id, secret) = (write.id, write.secret);
            self.secret_copy.handed(id, secret);
            let clear_after = secret.then_some(SECRET_CLEAR_AFTER);
            clipboard.write(id, secret, clear_after, Box::new(move || write.text()));
        }
    }

    /// Whether the exit waits for a secret copy to be cleared from the clipboard: it asks the
    /// clipboard to clear it now, and waits at most [`EXIT_CLEAR_WAIT`] (ADR 0283).
    pub(super) fn clipboard_holds_exit(&mut self) -> bool {
        let Some(clipboard) = &self.clipboard else {
            return false;
        };
        match self.secret_copy.hold_exit(Instant::now()) {
            Hold::Go => false,
            Hold::Ask(id) => {
                clipboard.clear_now(id);
                true
            }
            Hold::Wait => true,
        }
    }

    /// When an exit that waits for the clipboard goes on: `None` with none waiting.
    pub(super) fn clipboard_exit_deadline(&self) -> Option<Instant> {
        self.secret_copy.exit_held
    }

    /// Goes, if an exit waits for the clipboard and its time is up.
    pub(super) fn exit_after_clipboard(&mut self, event_loop: &Loop<'_>) {
        if self.secret_copy.exit_held.is_some() {
            self.go(event_loop);
        }
    }

    /// As the process ends with no exit oso agreed to: asks the clipboard to clear a secret copy
    /// at once, with no wait, which it may not get to before the process goes (ADR 0283).
    pub(super) fn clear_secret_copy_now(&mut self) {
        if let (Some(clipboard), Hold::Ask(id)) =
            (&self.clipboard, self.secret_copy.hold_exit(Instant::now()))
        {
            clipboard.clear_now(id);
        }
    }

    /// Takes in what the clipboard's threads report.
    pub(super) fn clipboard_event(&mut self, event_loop: &Loop<'_>, event: ClipboardEvent) {
        match event {
            ClipboardEvent::Written { id, fingerprint } => {
                self.editor.note_clipboard_written(id, fingerprint);
            }
            ClipboardEvent::Read(answer) => {
                let effects = self
                    .dispatcher
                    .clipboard_answered(&mut self.editor, &answer);
                self.apply(event_loop, effects);
            }
            ClipboardEvent::Image(contents) => self.clipboard_image(contents),
            ClipboardEvent::HasType(present) => self.paste_checked(event_loop, present),
            ClipboardEvent::NotAnswering => {
                self.editor.message("The clipboard is not answering");
                self.request_redraw();
            }
            ClipboardEvent::Cleared { id, cleared } => {
                let exit_waits = self.secret_copy.answered(id);
                if cleared {
                    self.editor
                        .message("Cleared the secret copy from the clipboard");
                    self.request_redraw();
                }
                if exit_waits {
                    self.go(event_loop);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{EXIT_CLEAR_WAIT, Hold, SecretCopy, may_read};

    #[test]
    fn only_the_last_write_if_secret_holds_an_exit() {
        let now = Instant::now();
        let mut copy = SecretCopy::default();
        assert_eq!(copy.hold_exit(now), Hold::Go, "nothing copied");
        copy.handed(1, true);
        copy.handed(2, false);
        assert_eq!(copy.hold_exit(now), Hold::Go, "a plain copy after it");
        copy.handed(3, true);
        assert!(!copy.answered(2), "not the one waited on");
        assert!(!copy.answered(3), "no exit waits");
        assert_eq!(copy.hold_exit(now), Hold::Go, "already answered");
    }

    #[test]
    fn an_exit_asks_once_and_waits_for_the_answer_or_its_time() {
        let now = Instant::now();
        let mut copy = SecretCopy::default();
        copy.handed(7, true);
        assert_eq!(copy.hold_exit(now), Hold::Ask(7));
        assert_eq!(copy.hold_exit(now), Hold::Wait);
        assert!(copy.answered(7), "the exit waits on it");
        assert_eq!(copy.hold_exit(now), Hold::Go);

        copy.handed(8, true);
        assert_eq!(copy.hold_exit(now), Hold::Ask(8));
        assert_eq!(
            copy.hold_exit(now + EXIT_CLEAR_WAIT),
            Hold::Go,
            "time is up"
        );
        assert_eq!(copy.hold_exit(now), Hold::Go, "and it is not asked again");
    }

    #[test]
    fn the_socket_never_reads_the_system_clipboard() {
        assert!(may_read(false, false), "the person's own keys");
        assert!(may_read(false, true));
        assert!(may_read(true, true), "a clipboard in memory, for the flows");
        assert!(!may_read(true, false));
    }
}
