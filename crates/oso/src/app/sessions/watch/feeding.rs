//! The screen feed's pass (ADR 0121, Q6 as amended): each hosted session's screen that
//! changed goes to the sessions worker, as the feed paces them. While the person has scrolled
//! a session's terminal back, its live rows go, which its terminal reads apart from the view;
//! each session's terminal is asked for them once it is installed.
//!
//! Must not depend on: how a frame is drawn, key presses, or the worker's thread.

use std::time::Instant;

use oso_core::buffer::BufferId;

use super::super::feed::{self, Now};
use crate::app::App;
use crate::sessions::hosted::Hosted;
use crate::sessions::screen::Evidence;
use crate::sessions::worker::SessionKey;

// A session's evidence keeps as many rows of the live screen as its terminal reads, each as
// long (ADR 0121's 40 rows of at most 1 KiB).
const _: () =
    assert!(oso_term::limits::LIVE_ROWS_MAX as usize == crate::sessions::screen::MAX_ROWS);
const _: () =
    assert!(oso_term::limits::LIVE_ROW_BYTES_MAX == crate::sessions::screen::MAX_ROW_BYTES);

/// What the feed knows of a session's screen as it sends it.
struct Screen<'a> {
    /// Its program reads a password.
    password: bool,
    /// The live rows its terminal read while the view is scrolled back.
    live: Option<&'a [String]>,
    title: &'a str,
    progress: Option<crate::sessions::screen::Progress>,
}

impl Screen<'_> {
    /// The evidence the worker gets: while its program reads a password, no row leaves the UI
    /// thread, live or not, and the worker holds the state (ADR 0120, Q17; ADR 0121); scrolled
    /// back, the live rows, never the person's view; else `rows`, the grid's.
    fn evidence(&self, rows: impl FnOnce() -> Vec<String>) -> Evidence {
        if self.password {
            return Evidence::echo_off(self.title, self.progress);
        }
        match self.live {
            Some(live) => Evidence::new(live.iter().map(String::as_str), self.title, self.progress),
            None => {
                let rows = rows();
                Evidence::new(rows.iter().map(String::as_str), self.title, self.progress)
            }
        }
    }
}

impl App {
    /// Sends each hosted session's screen that changed to the worker, as the feed paces them
    /// (ADR 0121, Q6). Runs after snapshots are merged, and when a change that waited is due.
    pub(in crate::app) fn feed_sessions(&mut self) {
        let Some(worker) = &self.sessions else {
            return;
        };
        let now = Instant::now();
        let mut unasked: Vec<BufferId> = Vec::new();
        // By the table, whose sessions each name their buffer: one lookup each.
        for session in self.hosting.table().iter() {
            let Some((id, terminal)) = session
                .buffer
                .and_then(|id| self.terminals.map.get(id).map(|terminal| (id, terminal)))
            else {
                continue;
            };
            if !terminal.live_asked && terminal.terminal.is_some() {
                unasked.push(id);
            }
            let progress = terminal.progress.and_then(feed::progress);
            let scrolled = terminal.grid.scrolled();
            let live = (scrolled > 0).then(|| terminal.grid.live_rows()).flatten();
            // Scrolled back, only the live rows count: moving the view sends nothing.
            let generation = if live.is_some() {
                terminal.grid.live_generation()
            } else {
                terminal.grid.generation()
            };
            let screen = Now {
                generation,
                title: &terminal.title,
                progress,
                scrolled,
                live: live.is_some(),
            };
            if self.watch.feed.look(session.key, screen, now) {
                let secret = session.buffer.and_then(|id| self.editor.buffer(id));
                let password = secret.is_some_and(crate::app::terminals::reads_a_password);
                let screen = Screen {
                    password,
                    live,
                    title: &terminal.title,
                    progress,
                };
                worker.send_screen(session.key, screen.evidence(|| terminal.grid.row_texts()));
            }
        }
        for id in unasked {
            self.ask_live_rows(id);
        }
        // A change still due was of a session or terminal that went: it is forgotten, so
        // that the loop does not wake for it again and again.
        if self.watch.feed.due().is_some_and(|due| due <= now) {
            let live: std::collections::HashSet<SessionKey> = self
                .hosting
                .table()
                .iter()
                .filter(|s| {
                    s.buffer
                        .is_some_and(|id| self.terminals.map.get(id).is_some())
                })
                .map(|s| s.key)
                .collect();
            self.watch.feed.keep(|key| live.contains(&key));
        }
    }

    /// Whether `session`'s state may be old: its terminal is scrolled back and no live rows of
    /// it could be read, so the feed holds its last screen (ADR 0121, Q6 as amended). A
    /// terminal reads them as its view leaves the bottom, so this is a read the library
    /// refused, or one not asked yet.
    pub(in crate::app) fn stale_screen(&self, session: &Hosted) -> bool {
        session
            .buffer
            .and_then(|id| self.terminals.map.get(id))
            .is_some_and(|terminal| {
                terminal.grid.scrolled() > 0 && terminal.grid.live_rows().is_none()
            })
    }

    /// Asks session terminal `id`'s thread for the live screen's last rows while its view is
    /// scrolled back, once its terminal is installed: started, or carried over a restart.
    fn ask_live_rows(&mut self, id: BufferId) {
        let Some(hosted) = self.terminals.map.get_mut(id) else {
            return;
        };
        if let Some(terminal) = &hosted.terminal {
            terminal.read_live(oso_term::limits::LIVE_ROWS_MAX);
            hosted.live_asked = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Screen;
    use crate::sessions::screen::Evidence;

    fn screen(password: bool, live: Option<&[String]>) -> Screen<'_> {
        Screen {
            password,
            live,
            title: "claude",
            progress: None,
        }
    }

    /// A password prompt under a scrolled-back view sends no row, not even the live ones.
    #[test]
    fn a_password_prompt_sends_no_live_row() {
        let live = ["Password:".to_owned()];
        let sent = screen(true, Some(&live)).evidence(|| panic!("no rows are read"));
        assert!(sent.is_echo_off());
        assert!(sent.rows().is_empty());
    }

    #[test]
    fn scrolled_back_the_live_rows_go_and_else_the_grids() {
        let live = ["❯ ".to_owned()];
        let sent = screen(false, Some(&live)).evidence(|| panic!("the view is not read"));
        assert_eq!(sent, Evidence::new(["❯"].into_iter(), "claude", None));
        let sent = screen(false, None).evidence(|| vec!["at the bottom".to_owned()]);
        assert_eq!(sent.rows(), ["at the bottom"]);
    }
}
