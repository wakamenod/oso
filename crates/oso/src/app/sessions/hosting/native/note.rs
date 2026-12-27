//! A native session's run state and its modeline note (ADR 0165): `starting`, nothing while it
//! runs, or `working 3m` while a turn does and no row above its composer says it (`doing`), or
//! `interrupting` (step 2c), `stopped` or `failed`, `compacting` while a compaction is under way
//! (`compacting`), how many of its messages wait (step 2), then its status line (part 3a,
//! `status`), each part once known, joined by ` · `, its window's share in a severity's face from
//! 70% (part 3a, amended). The note is written here alone; a narrow modeline drops its parts from
//! the right. Its footer's words are written with it (ADR 0170): the modeline of a window that
//! shows the footer says the note without the model and the mode, which the footer says from the
//! same values.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::time::{SystemTime, UNIX_EPOCH};

use oso_core::editor::Editor;

use super::opencode::Watch;
use crate::app::App;
use crate::sessions::hosted::Run;
use crate::sessions::native::footer::{Footer, Said};
use crate::sessions::native::status::{Clock, SEPARATOR};
use crate::sessions::worker::SessionKey;

/// Where a native session's process is, as its modeline says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NativeState {
    /// Its process is being started.
    Starting,
    Running,
    /// It ended, or came back from oso's last run with no process.
    Stopped,
    /// It ended with an error.
    Failed,
}

impl NativeState {
    fn said(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
}

/// The time now, and in the local time zone, once that is known.
pub(super) fn clock(editor: &Editor) -> Option<Clock> {
    editor.utc_offset().map(now)
}

/// The time `at`, in the time zone `clock` is in.
pub(super) fn at(at: SystemTime, clock: Clock) -> Clock {
    read(at, clock.offset)
}

fn now(offset: i32) -> Clock {
    read(SystemTime::now(), offset)
}

fn read(at: SystemTime, offset: i32) -> Clock {
    let since = at.duration_since(UNIX_EPOCH);
    Clock {
        now: since.map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        }),
        offset,
    }
}

impl App {
    /// Where native session `key`'s process is, as the session table names it, for what
    /// waits for it to run, as a review's question does (ADR 0176, part O-2): `None` for a
    /// session that is not a native one.
    pub(in crate::app) fn native_run(&self, key: SessionKey) -> Option<Run> {
        let native = self.hosting.natives.map.get(&key)?;
        Some(match (&native.stream, native.state) {
            (Some(stream), _) => Run::Running {
                child: stream.pid(),
            },
            (None, NativeState::Starting) => Run::Starting,
            (None, NativeState::Failed) => Run::Failed,
            (None, _) => Run::Stopped,
        })
    }

    /// Sets native session `key`'s run state, and its modeline's note.
    pub(super) fn set_native_state(&mut self, key: SessionKey, state: NativeState) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.state = state;
        }
        self.write_native_note(key);
    }

    /// Native session `key`'s modeline note: its run's state, how many wait, and its status
    /// line; and its footer. Returns whether either changed.
    pub(super) fn write_native_note(&mut self, key: SessionKey) -> bool {
        let wake = self.wake_note(key).unwrap_or_default();
        let working = self.working_note(key).unwrap_or_default();
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return false;
        };
        let interrupting = native.interrupt.interrupting();
        let state = match native.state {
            NativeState::Running if interrupting => "interrupting",
            state => state.said(),
        };
        // Remote Control's mark first, as a narrow modeline drops its parts from the right
        // (ADR 0181), and with it a mode no key here gave, which decides what asks.
        let strayed = native.mode.strayed().filter(|_| native.remote.marked());
        let queued = match native.composing.queued() {
            0 => String::new(),
            count => format!("{count} queued"),
        };
        let steered = if native.rows.steer_waits() {
            "steered"
        } else {
            ""
        };
        let mark = native.remote.mark_with(strayed).unwrap_or_default();
        let compacting = match native.status.compacting.state.under_way() {
            true => "compacting",
            false => "",
        };
        let front = [
            mark.as_str(),
            state,
            &working,
            compacting,
            steered,
            &queued,
            &wake,
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(SEPARATOR);
        let of_opencode = native
            .opencode
            .as_ref()
            .and_then(|watch| watch.offered.effort());
        let effort = native.choice.effort().or(of_opencode);
        // Once: in the mark, unless that leaves it out, as it does going off.
        let in_mark = native.remote.mark().is_some_and(|alone| alone != mark);
        let mode = native.mode.in_force();
        let line = &native.status.line;
        let clock = clock(&self.editor).unwrap_or_else(|| now(0));
        let ([note, beside], tone) = line.notes(&front, (mode.filter(|_| !in_mark), effort), clock);
        let mut model = String::new();
        line.write_model(effort, &mut model);
        let said = Said {
            runs: matches!(native.state, NativeState::Starting | NativeState::Running),
            mode,
            unshown: native.mode.unshown(),
            strayed: native.mode.strays_now(),
            changing: native.mode.changing(),
        };
        let mut footer = Footer::of(said, &model);
        if said.runs && native.opencode.as_ref().is_some_and(Watch::own) {
            footer = footer.of_opencodes_own();
        }
        let agent = (native.opencode.as_ref()).and_then(|watch| watch.offered.agent());
        if let Some((name, others)) = agent.filter(|_| said.runs) {
            footer = footer.with_agent(&name, others);
        }
        let buffer = native.buffer;
        // The note beside the footer is the whole's parts, and changes with the two.
        let same = native.status.footer.as_ref() == Some(&footer)
            && native.status.tone == tone
            && (self.editor.buffer(buffer)).is_some_and(|b| b.mode_note() == note);
        if !same {
            native.status.footer = Some(footer);
            native.status.tone.clone_from(&tone);
            self.editor.set_mode_note_tone(buffer, tone);
            self.editor.set_mode_note(buffer, note);
            self.editor.set_footer(buffer, Some(beside));
        }
        !same
    }
}
