//! What ends a program under the debugger but itself (ADR 0371): the person, oso's own exit, and what is gone or trusted no
//! more; and where its output shows.
//!
//! Must not depend on: the messages an adapter sends.

use std::time::Duration;

use oso_core::buffer::BufferId;
use oso_dap::session::Session;

use crate::app::App;

/// How long oso's exit waits for the debuggers to end their programs, all together.
const QUIT_WAIT: Duration = Duration::from_secs(1);

impl App {
    /// `debug-quit`: ends the program of `buffer`'s root, or gives its start up.
    pub(in crate::app::debug) fn quit_debugging(&mut self, buffer: BufferId) {
        let root = self.debug_root(buffer);
        if self.no_start(&root) {
            return self.editor.echo("The program is not started");
        }
        match self
            .debugger
            .live
            .iter_mut()
            .find(|live| live.root() == root)
        {
            Some(live) => {
                live.end();
                let said = format!("Ending {}\u{2026}", live.name);
                self.editor.echo_withheld_text(said);
            }
            None => self.editor.echo("No program is debugged here"),
        }
    }

    /// `debug-show-output`.
    pub(in crate::app::debug) fn show_debug_output(&mut self, buffer: BufferId) {
        let root = self.debug_root(buffer);
        // What a program in a terminal prints is there.
        let here = (self.debugger.live.iter()).find(|live| live.root() == root);
        let terminal = here.and_then(|live| live.terminal);
        match terminal.or_else(|| self.debug_output(&root)) {
            Some(output) => self.show_debugged_output(output),
            None => self.editor.echo("No program was debugged here"),
        }
    }

    /// Ends the sessions whose output or terminal is gone, or whose project is trusted no more.
    pub(in crate::app::debug) fn end_sessions_not_wanted(&mut self) {
        for live in &mut self.debugger.live {
            let trusted = live.trust.project_trusted(&self.editor);
            if !trusted {
                live.trust.revoke();
            }
            let gone = |buffer| self.editor.buffer(buffer).is_none();
            if !trusted || gone(live.output) || live.terminal.is_some_and(gone) {
                live.end();
            }
        }
    }

    /// The programs under the debugger, by their sessions' numbers, with the output of each: what a restart
    /// refuses for, or was agreed to end.
    pub(in crate::app) fn programs_debugged(&self) -> Vec<(u64, BufferId)> {
        (self.debugger.live.iter())
            .map(|live| (live.number, live.output))
            .collect()
    }

    /// Ends every session as oso quits. With one, the exit waits for it, at most [`QUIT_WAIT`] for all.
    pub(in crate::app) fn leave_debugger(&mut self) {
        self.debugger.starting = None;
        let live = std::mem::take(&mut self.debugger.live);
        let sessions: Vec<&Session> = live.iter().map(|live| &live.session).collect();
        Session::quit(&sessions, QUIT_WAIT);
    }
}
