//! A native session's interrupt in the app (ADR 0165, step 2c): `C-c C-k` ends the turn under
//! way, and `C-u C-c C-c` sends the composer's text ahead of the queue once it ended. The rules
//! are `sessions::native::control`'s and `interrupt`'s, and the queue's `queue`'s: this
//! carries out what they come to, at the times they set.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - On tier 2 the process stays; on tier 1 it is interrupted with a signal, stopped if it does
//!   not end, and resumed once it ended (`end`), as a resume is, under the trust judged then.
//!   Windows has no tier 1: a signal there would end `claude` at once and leave its tools.
//! - The person's interrupt also drops what they sent into the turn and the CLI has not read
//!   (ADR 0303), which goes back to them (`stopped`); a send now's does not.
//! - The queue pauses with the person's interrupt; a send now goes first and the queue goes on.
//! - Why tier 2 is off, and why a request fell back, are logged as the CLI said them, escaped.
//! - The control layer's answers and deadlines reach it through `control`.

use std::time::Instant;

use crate::app::App;
use crate::sessions::driver::request::Request;
use crate::sessions::native::interrupt::{NotBegun, Then};
use crate::sessions::worker::SessionKey;

/// Whether a signal reaches the CLI alone, so that it ends its own tools: not on Windows, where
/// the process ends at once and what it started goes on.
pub(super) const SIGNALS: bool = cfg!(unix);

/// How the person's interrupt went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Interrupted {
    /// It is under way, or was already.
    Yes,
    /// No turn runs to interrupt.
    NoTurn,
    /// Nothing carries it: said.
    No,
}

impl App {
    /// Interrupts native session `key`'s turn under way, pausing its queue if `pause` (the
    /// person's `C-c C-k`, not a send now's, which goes first). Says how it went.
    pub(super) fn native_interrupt(&mut self, key: SessionKey, pause: bool) -> Interrupted {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return Interrupted::NoTurn;
        };
        let (Some(control), true) = (native.control.as_mut(), native.composing.busy) else {
            return Interrupted::NoTurn;
        };
        let then = match native.interrupt.begin(control, Instant::now()) {
            Ok(then) => then,
            Err(NotBegun::Already) => {
                self.editor.message("The turn is being interrupted");
                return Interrupted::Yes;
            }
            Err(NotBegun::NoWay) => {
                self.editor.message(
                    "This claude takes no interrupt request: session-stop stops the session",
                );
                return Interrupted::No;
            }
        };
        // The person's stop means that nothing goes on: what the CLI has not read comes back too.
        let then = match then {
            Then::Request(id) if pause && native.rows.steer_waits() => Then::Drop(id),
            then => then,
        };
        if pause {
            native.composing.interrupted();
            native.composing.steering.stop();
        }
        self.drop_calls_of_a_stopped_turn(key);
        self.editor.message("Interrupting the turn…");
        self.interrupt_step(key, then);
        self.draw_queue(key);
        Interrupted::Yes
    }

    /// Carries out `then` for native session `key`.
    pub(super) fn interrupt_step(&mut self, key: SessionKey, then: Then) {
        if let Then::Log(why) = &then {
            return log::info!("native session control: {why:?}");
        }
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let Some(stream) = &native.stream else {
            return;
        };
        match then {
            Then::Log(_) => {}
            Then::Request(id) | Then::Drop(id) => {
                let request = match then {
                    Then::Drop(_) => Request::InterruptAndDrop,
                    _ => Request::Interrupt,
                };
                if stream.request(id, request).is_err()
                    && let Some(control) = native.control.as_mut()
                {
                    let then = native.interrupt.not_written(control, Instant::now());
                    for then in then {
                        self.interrupt_step(key, then);
                    }
                }
            }
            // One not written is written again when its wait ends.
            Then::Cancel => self.cancel_on_opencode(key),
            Then::Signal => {
                stream.interrupt();
                self.native_note_row(
                    key,
                    "Interrupted with a signal: claude ends, and resumes its conversation.",
                );
            }
            Then::Stop => super::remote::stop(native),
            Then::GaveUp => {
                self.editor
                    .message("The interrupt went unanswered: session-stop stops the session");
                self.write_native_note(key);
            }
        }
    }
}
