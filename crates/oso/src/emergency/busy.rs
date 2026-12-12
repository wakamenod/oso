//! The busy mark: when the UI thread went into oso's handling of an event, and the command it
//! ran there (ADR 0279). The UI thread logs a stall on the way out.
//!
//! Must not depend on: `app`, `dispatch` or winit; the app says what kind of event it handles,
//! and the dispatcher which command runs.
//!
//! A stall line names the kind of event and the command, and never a buffer, a file or text
//! (ADR 0028), so the log's gate around a secret buffer has nothing to hold back (ADR 0078).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::Shared;

/// A stall this long or longer is logged as the UI thread comes back.
pub(super) const STALL: Duration = Duration::from_millis(250);

/// What the UI thread is doing: since when, and what it ran.
pub(super) struct Busy {
    /// What [`Busy::since`] counts from.
    origin: Instant,
    /// When the UI thread went into the handler, in milliseconds after `origin` plus one, or 0
    /// while it waits for events. Only the UI thread writes it.
    since: AtomicU64,
    /// The last command that ran since then, if any. Only the UI thread writes it, and nothing
    /// else holds it but to read it, so the UI thread never waits for it long.
    command: Mutex<Option<&'static str>>,
}

impl Busy {
    pub(super) fn new() -> Self {
        Self {
            origin: Instant::now(),
            since: AtomicU64::new(0),
            command: Mutex::new(None),
        }
    }

    /// When the UI thread went into the handler, in milliseconds after `origin` plus one, or 0
    /// while it waits.
    #[cfg(test)]
    pub(super) fn since(&self) -> u64 {
        self.since.load(Ordering::Relaxed)
    }

    /// The last command that ran in the event under way, if any.
    pub(super) fn command(&self) -> Option<&'static str> {
        *self.command.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn ran(&self, command: &'static str) {
        *self.command.lock().unwrap_or_else(PoisonError::into_inner) = Some(command);
    }

    fn enter(&self, now: Instant) -> bool {
        if self.since.load(Ordering::Relaxed) != 0 {
            return false;
        }
        *self.command.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let millis = u64::try_from(now.saturating_duration_since(self.origin).as_millis())
            .unwrap_or(u64::MAX - 1);
        self.since.store(millis + 1, Ordering::Relaxed);
        true
    }

    fn leave(&self) {
        self.since.store(0, Ordering::Relaxed);
    }
}

/// The kind of event the UI thread handles, which a stall line names when no command ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The window opening.
    Start,
    /// A key or the input method.
    Key,
    /// The mouse or the wheel.
    Mouse,
    /// Drawing a frame.
    Frame,
    /// Any other event from the window.
    Window,
    /// Something another thread sent.
    Thread,
    /// What runs before the loop waits for the next events.
    TurnEnd,
    /// The OS asks oso to end.
    #[cfg(target_os = "macos")]
    Quit,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Self::Start => "the window's start",
            Self::Key => "a key event",
            Self::Mouse => "a mouse event",
            Self::Frame => "a frame",
            Self::Window => "a window event",
            Self::Thread => "an event from a thread",
            Self::TurnEnd => "the end of a turn",
            #[cfg(target_os = "macos")]
            Self::Quit => "the OS's request to end",
        }
    }
}

/// The UI thread is handling an event, until this is dropped, on any way out. A handler that
/// runs inside another's keeps the outer one's mark.
pub struct BusyScope {
    shared: Arc<Shared>,
    phase: Phase,
    entered: Instant,
    /// This scope set the mark, and clears it.
    outer: bool,
}

impl BusyScope {
    pub(super) fn enter(shared: &Arc<Shared>, phase: Phase) -> Self {
        let entered = Instant::now();
        Self {
            outer: shared.busy.enter(entered),
            shared: Arc::clone(shared),
            phase,
            entered,
        }
    }
}

impl Drop for BusyScope {
    fn drop(&mut self) {
        if !self.outer {
            return;
        }
        let busy = &self.shared.busy;
        busy.leave();
        if let Some(line) = stall_line(self.entered.elapsed(), self.phase, busy.command()) {
            log::warn!("{line}");
        }
    }
}

/// What the log says of an event that took `took`, if it was long enough to say anything.
pub(super) fn stall_line(took: Duration, phase: Phase, command: Option<&str>) -> Option<String> {
    if took < STALL {
        return None;
    }
    let mut line = format!(
        "the UI thread was busy for {} ms in {}",
        took.as_millis(),
        phase.as_str()
    );
    if let Some(command) = command {
        line.push_str(", which ran ");
        line.push_str(command);
    }
    Some(line)
}
