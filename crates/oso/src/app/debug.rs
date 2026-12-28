//! The debugger in the app (ADR 0371): which adapter there is (`find`), what the person named to be
//! debugged (`program`), whether a build made it (`made`), what is looked at on the disk before a start
//! (`look`), the way to a start (`start`), the sessions that go on (`sessions`), and what the windows show of them
//! (`shown`).
//!
//! Must not depend on: the window system or the drawing.
//!
//! - A session starts at the person's command alone, in a project trusted then and just before the start.
//! - What a program printed, and where it stops, is said withheld from agents.

use std::path::{Path, PathBuf};
use std::thread;

use oso_core::buffer::BufferId;
use oso_core::editor::DebugRequest;

use super::{App, UserEvent};
use made::Known;
use sessions::{Live, StopPlace};
use start::Starting;

mod find;
mod look;
mod made;
mod program;
mod sessions;
mod shown;
mod start;

/// The most programs debugged at once.
const MAX_SESSIONS: usize = 2;

/// The debugger's state in the app.
#[derive(Default)]
pub(super) struct Debugger {
    /// The number of the start or the session made last.
    last: u64,
    starting: Option<Starting>,
    live: Vec<Live>,
    known: Known,
    /// The buffer that the programs of each root print in.
    outputs: Vec<(PathBuf, BufferId)>,
    /// How often breakpoints had changed when they were sent last.
    breakpoints: u64,
    /// What the marks shown were worked out from.
    seen: shown::Seen,
}

/// What the debugger's threads did.
#[derive(Debug)]
pub enum Done {
    /// The files that a start asked to look at.
    Looked(look::Looked),
    /// The session of this number has something to report.
    News(u64),
    /// Where a program stands, among the project's files.
    Stands(StopPlace),
}

impl App {
    /// Carries out what commands asked of the debugger, and ends what may go on no more.
    pub(super) fn sync_debugger(&mut self) {
        for request in self.editor.take_debug_requests() {
            match request {
                DebugRequest::Start { buffer, line } => self.debug(buffer, line),
                DebugRequest::Build { command } => self.debug_after(&command),
                DebugRequest::Made(made) => self.debug_made(made),
                DebugRequest::Replace => self.debug_instead(),
                DebugRequest::Go { buffer, by } => self.debug_goes(buffer, by),
                DebugRequest::Quit { buffer } => self.quit_debugging(buffer),
                DebugRequest::ShowOutput { buffer } => self.show_debug_output(buffer),
            }
            self.request_redraw();
        }
        self.give_up_start();
        self.end_sessions_not_wanted();
        self.send_breakpoints();
        self.show_debug_rows();
    }

    /// Carries out what the debugger's threads found.
    pub(super) fn debugger_done(&mut self, done: Done) {
        match done {
            Done::Looked(looked) => self.debug_looked(looked),
            Done::News(number) => self.debug_news(number),
            Done::Stands(place) => self.debug_stands(&place),
        }
        self.request_redraw();
    }

    /// The root that `buffer` is for: that of the programs that print in it, or its own.
    fn debug_root(&self, buffer: BufferId) -> PathBuf {
        let printed = self.debugger.outputs.iter().find(|(_, of)| *of == buffer);
        printed.map_or_else(|| self.editor.run_root(buffer), |(root, _)| root.clone())
    }

    /// The buffer that the programs of `root` print in, if it is still there.
    fn debug_output(&self, root: &Path) -> Option<BufferId> {
        let (_, output) = (self.debugger.outputs.iter()).find(|(of, _)| of == root)?;
        self.editor.buffer(*output).is_some().then_some(*output)
    }

    /// Runs `job`, which reads the disk, on a thread. Whether it started, which is said if not.
    fn debug_on_thread(&mut self, job: impl FnOnce() -> Done + Send + 'static) -> bool {
        let waker = self.waker.clone();
        let spawned = (thread::Builder::new().name("oso-debug-look".into())).spawn(move || {
            let _ = waker.send(UserEvent::Debugger(job()));
        });
        if let Err(error) = &spawned {
            (self.editor).error(format!("The program could not be looked at: {error}"));
        }
        spawned.is_ok()
    }
}
