//! A hosted session's terminal (ADR 0121, step 1): its buffer `*claude: NAME*`, made at once
//! and given its terminal when the start thread started it, its end, the stopped buffers a
//! start of oso brings back, and `C-x k`, which archives the session.
//!
//! Must not depend on: key presses or how a frame is drawn, beyond a window's size.

use std::path::Path;

use oso_core::buffer::BufferId;
use oso_term::End;

use super::now_ms;
use crate::app::{App, UserEvent};
use crate::sessions::driver::Driver;
use crate::sessions::hosted::{Run, TuiProcess};
use crate::sessions::start::{Ready, Started, TerminalOrder};
use crate::sessions::state::Exit;
use crate::sessions::worker::{Job, SessionKey};
use crate::terminal::hosted;

/// What a stopped session's modeline says.
pub(super) const STOPPED: &str = "stopped: session-resume to continue";

/// What the modeline of a buffer says whose session oso no longer keeps, past the most it
/// keeps.
const FORGOTTEN: &str = "forgotten: oso keeps the 256 sessions that changed last";

/// A session buffer's name: what it runs, and the session's own.
pub(in crate::app) fn buffer_name(driver: Driver, name: &str) -> String {
    format!("*{}: {name}*", driver.name())
}

impl App {
    /// The terminal session `key`, named `name`, starts in: `reuse`'s buffer, started over, or
    /// a new one. Either is shown, unless not `shown` (an agent's start, ADR 0144), and says it is
    /// starting until the start thread reports.
    pub(super) fn session_terminal(
        &mut self,
        key: SessionKey,
        name: &str,
        reuse: Option<BufferId>,
        shown: bool,
    ) -> TerminalOrder {
        let buffer = match reuse.filter(|id| self.editor.buffer(*id).is_some()) {
            Some(id) => {
                self.terminals.map.restart(id);
                self.terminal_restarted(id);
                id
            }
            None => {
                let called = self.session_buffer_name(key, Driver::Claude, name);
                let id = self.editor.add_terminal_buffer(&called);
                self.terminals.map.add(id);
                id
            }
        };
        self.mark_session_buffer(key, buffer);
        // Its `claude` is given the record's name now (ADR 0155).
        if let Some(session) = self.hosting.table.get_mut(key) {
            session.launched_as = None;
        }
        // Running from now on, as a terminal is while its shell is found: an exit asks first.
        let size = self.prepare_terminal(buffer, shown);
        self.editor.set_mode_note(buffer, String::new());
        self.hosting.starting.insert(key, buffer);
        let ready = self.waker.clone();
        TerminalOrder {
            buffer,
            settings: self.terminal_settings(),
            env: self.configuration.session_env().to_vec(),
            size,
            palette: self.terminal_palette(),
            ready: Box::new(move || {
                ready.send(UserEvent::Terminal(buffer));
            }),
            handed: None,
            tells: self.hosting.tells(key),
        }
    }

    /// The start thread started session `key`'s terminal: its buffer takes it. Returns
    /// whether it did; a buffer killed meanwhile drops it, which hangs it up.
    pub(super) fn session_terminal_started(&mut self, key: SessionKey, ready: Ready) -> bool {
        self.hosting.starting.remove(&key);
        let Ready {
            buffer,
            started: Started::Terminal(terminal),
            shell,
            passed_over,
            directory,
            child_started,
            ..
        } = ready
        else {
            return false;
        };
        // The start thread waited for the spawn: this is the child's id while it runs, and
        // none once it was reaped.
        let child = terminal.pid();
        if !self.install_terminal(buffer, terminal, &passed_over) {
            return false;
        }
        if let Some(hosted) = self.terminals.map.get_mut(buffer) {
            hosted.note_stale = true;
        }
        let Some(session) = self.hosting.table.get_mut(key) else {
            return false;
        };
        session.buffer = Some(buffer);
        session.started_here(child);
        session.archived = false;
        // Its `claude`, which a native resume waits to be gone for (ADR 0165, part 4d-2); with
        // its id not known yet, an earlier TUI's, which may still run, is kept.
        let started = child.map(|pid| TuiProcess {
            pid,
            started: child_started
                .filter(|(started_pid, _)| *started_pid == pid)
                .map(|(_, at)| at),
        });
        session.tui_process = started.or(session.tui_process);
        let name = session.name.clone();
        // The path only: the environment's values are never shown (ADR 0120). Not logged: an
        // adopted or forked session's name and directory come from a transcript (ADR 0145).
        self.editor.note_unlogged(format!(
            "Started session {name} with {} in {}",
            shell.display(),
            directory.display()
        ));
        if let Some(worker) = &self.sessions {
            worker.send(Job::Start(key, true));
        }
        true
    }

    /// Session `key` did not start: a new buffer goes, and a resumed one is stopped again.
    pub(super) fn session_terminal_not_started(&mut self, key: SessionKey) {
        let Some(buffer) = self.hosting.starting.remove(&key) else {
            return;
        };
        let kept = self
            .hosting
            .table
            .get(key)
            .is_some_and(|session| session.buffer == Some(buffer));
        self.editor.set_running(buffer, false);
        if kept {
            self.show_stopped(buffer, STOPPED);
        } else {
            self.editor.kill_buffer(buffer);
        }
    }

    /// Before a terminal's handle is dropped: the program of `buffer` ended as `end`. If it is
    /// a session's, the session is stopped or failed, and its modeline says how to go on.
    pub(in crate::app) fn session_terminal_ended(&mut self, buffer: BufferId, end: &End) {
        let Some(key) = self.hosting.table.by_buffer(buffer).map(|s| s.key) else {
            return;
        };
        let status = match end {
            End::Exited(status) => status.code(),
            End::Closed => None,
            // A terminal that failed is a session that failed.
            End::Failed(_) => Some(-1),
        };
        // A hang-up the session list asked for ends it as stopped (ADR 0121, step 3), as does
        // one for a switch back to native (ADR 0165, part 4d-2).
        let stopped = self.watch.take_hung_up(key);
        let switching = self.hosting.natives.switches.ending(key).is_some();
        let status = if stopped || switching {
            Some(0)
        } else {
            status
        };
        let child = (self.hosting.table.get(key)).and_then(|session| match session.run {
            Run::Running { child } => child,
            _ => None,
        });
        let Some(exit) = self.hosting.table.ended(key, status, now_ms()) else {
            return;
        };
        // Reaped: its `claude` is gone (ADR 0165, part 4d-2). An end with no status may have
        // left it running: kept, by its id alone if its start recorded none (a TUI carried
        // over an `oso-restart`).
        if let Some(session) = self.hosting.table.get_mut(key) {
            session.tui_process = match end {
                End::Exited(_) => None,
                _ => (session.tui_process)
                    .or_else(|| child.map(|pid| TuiProcess { pid, started: None })),
            };
        }
        let note = match exit {
            Exit::Stopped => STOPPED.to_owned(),
            Exit::Failed => format!(
                "failed ({}): session-resume to continue",
                hosted::ended(end)
            ),
        };
        self.show_stopped(buffer, &note);
        if let Some(worker) = &self.sessions {
            worker.send(Job::Exited(key, exit));
        }
        // A worker's failure wakes its orchestrator; oso's stop or a switch is a clean end
        // (ADR 0302, step 4).
        self.wake_on_tui_exit(key, exit, status);
        self.remember_sessions();
        // Taken back natively, after the event (ADR 0165, part 4d-2).
        if self.tui_end_comes_back(key, end, stopped) {
            return;
        }
        // An orchestrator stopped for its successor: that starts now (ADR 0136, step 5).
        self.replaced_orchestrator_ended(key, matches!(end, End::Exited(_)));
    }

    /// Brings session `key` back as a terminal buffer with no process, which says
    /// [`STOPPED`]. Nothing starts.
    pub(super) fn bring_back_stopped(&mut self, key: SessionKey) {
        let Some(session) = self.hosting.table.get(key) else {
            return;
        };
        // A native session comes back as one (ADR 0165).
        if session.native {
            return self.bring_back_native(key);
        }
        let name = session.name.clone();
        let called = self.session_buffer_name(key, Driver::Claude, &name);
        let buffer = self.editor.add_terminal_buffer(&called);
        self.terminals.map.add(buffer);
        self.editor.set_running(buffer, false);
        self.show_stopped(buffer, STOPPED);
        if let Some(session) = self.hosting.table.get_mut(key) {
            session.buffer = Some(buffer);
            session.run = Run::Stopped;
        }
        self.mark_session_buffer(key, buffer);
    }

    /// `buffer` is session `key`'s terminal: session mode's keys apply in it, its modeline says
    /// `Session`, and it is in the project of the directory the session runs in (ADR 0132).
    pub(super) fn mark_session_buffer(&mut self, key: SessionKey, buffer: BufferId) {
        // A new session is only reserved yet, with its directory.
        let Some(directory) = self.hosting.table.directory(key).map(Path::to_path_buf) else {
            return;
        };
        self.editor.set_hosts_session(buffer, true);
        self.editor.request_directory_project(buffer, &directory);
    }

    /// `buffer`'s terminal has no program, and its modeline says `note`.
    /// Keeps the table within its cap: a buffer whose session went past it says so.
    pub(super) fn prune_sessions(&mut self) {
        for (key, id, buffer) in self.hosting.table.prune() {
            self.hosting.trusts.remove(&key);
            // The images of a session dropped go with it (ADR 0142).
            self.drop_session_images(id);
            let Some(buffer) = buffer else {
                continue;
            };
            self.show_stopped(buffer, FORGOTTEN);
            // No session to act on any more: a plain terminal's keys (ADR 0132).
            self.editor.set_hosts_session(buffer, false);
        }
    }

    fn show_stopped(&mut self, buffer: BufferId, note: &str) {
        if let Some(hosted) = self.terminals.map.get_mut(buffer) {
            hosted.ended = Some(note.to_owned());
            hosted.note_stale = true;
        }
    }

    /// The terminals of `buffers` went with their buffers (`C-x k`): their sessions are
    /// archived, as oso hangs their `claude` up, and do not come back at the next start
    /// (ADR 0121, Q3).
    pub(in crate::app) fn archive_killed_sessions(&mut self, buffers: &[BufferId]) {
        let gone: Vec<(SessionKey, bool, crate::sessions::identity::SessionId)> = self
            .hosting
            .table
            .iter()
            .filter(|session| {
                session
                    .buffer
                    .is_some_and(|buffer| buffers.contains(&buffer))
            })
            .map(|session| (session.key, session.runs(), session.id.clone()))
            .collect();
        if gone.is_empty() {
            return;
        }
        for (key, ran, id) in gone {
            // An archived session's images go (ADR 0142), and a switch of it is over, with no
            // TUI a hand-off started (ADR 0165, part 4d).
            self.drop_session_images(id);
            self.hosting.natives.switches.forget(key);
            if let Some(session) = self.hosting.table.get_mut(key) {
                session.buffer = None;
                session.archived = true;
                session.bridge = None;
                session.run = Run::Stopped;
                session.changed = now_ms();
            }
            if ran && let Some(worker) = &self.sessions {
                worker.send(Job::Exited(key, Exit::Stopped));
            }
            // Gone, it holds no `all` barrier (ADR 0302, step 4).
            if ran {
                self.wake_on_tui_exit(key, Exit::Stopped, None);
            }
        }
        self.prune_sessions();
        self.remember_sessions();
    }
}
