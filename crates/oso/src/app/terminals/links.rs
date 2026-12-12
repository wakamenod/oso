//! A terminal's OSC 8 links in the app (ADR 0120, "OSC 52 writes and links, as amended"):
//! showing a link's target, opening it, and copying it, for `C-c RET`, `terminal-copy-link`, a
//! copy's point and the mouse.
//!
//! Must not depend on: how a link is found on the screen (`Grid`), in a copy (`copy::links`) or
//! under the pointer (`mouse::link`); the file a `file:` target names is looked at on a thread
//! of its own, never on the UI thread.
//!
//! - An address opens as `opener::address` opens any address a person asks for, as a link's
//!   hidden target: a plain `https` one opens; an `http` one, one whose host reads as another,
//!   and one over 2048 bytes are copied; any other scheme is said and copied.
//! - A `file:` target opens in oso, a directory as a listing, in the next window as a
//!   transcript's path does, if its host is empty, `localhost` or this machine's, its path is
//!   absolute with no `.` or `..`, and the file is there; a missing one is said, never made.
//!   Any other `file:` target is copied.
//! - What is said is withheld from agents unless the person let the channel read that
//!   terminal, and while its program reads a password; a copy is secret then too.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use oso_core::buffer::BufferId;
use oso_core::editor::CopyAt;
use oso_core::window::WindowId;

use super::super::opener::address::{Asked, MAX_SHOWN, Others, shown_address};
use super::super::{App, UserEvent};
use crate::git::printable;
use crate::terminal::directory;

/// The most looks for a `file:` link's file that run at once: one a hung mount holds is not
/// waited for.
const MAX_LOOKS: usize = 4;

/// The looks for a `file:` link's file under way.
#[derive(Debug, Default)]
pub(in crate::app) struct Looks(Arc<AtomicUsize>);

/// What the look for a `file:` link's file found, for the window it was asked in.
#[derive(Debug)]
pub(crate) struct Looked {
    window: WindowId,
    path: PathBuf,
    withheld: bool,
    /// Whether it is a directory, or why it cannot open.
    found: Result<bool, String>,
}

impl App {
    /// `C-c RET` (`open`) or `terminal-copy-link`: in a copy, the link at point; in a live
    /// terminal, the newest on the screen, which `C-c RET` enters copy mode at.
    pub(super) fn link_asked(&mut self, open: bool) {
        match self.copy_link() {
            Err(why) => self.editor.message(why),
            Ok(Some((terminal, target))) if open => self.open_terminal_link(terminal, &target),
            Ok(Some((terminal, target))) => self.copy_terminal_link(terminal, &target),
            Ok(None) => {
                let terminal = self.editor.current().0.buffer();
                let newest = (self.terminals.map.get(terminal))
                    .and_then(|hosted| hosted.grid.newest_link())
                    .map(|(_, link)| Arc::clone(&link.target));
                match newest {
                    None => self.editor.message("No link on the screen"),
                    Some(_) if open => self.copy_asked(CopyAt::NewestLink),
                    Some(target) => self.copy_terminal_link(terminal, &target),
                }
            }
        }
        self.request_redraw();
    }

    /// Shows `target`, a link's of the terminal `terminal`, in the echo area, and keeps it as
    /// the one a Command-click opens.
    pub(in crate::app) fn show_terminal_link(&mut self, terminal: BufferId, target: &Arc<str>) {
        if let Some(hosted) = self.terminals.map.get_mut(terminal) {
            hosted.link_shown = Some(Arc::clone(target));
        }
        let said = format!("Link to {}", shown_address(target));
        self.say_address(said, self.link_withheld(terminal));
    }

    /// Opens `target`, a link's of the terminal `terminal`.
    pub(in crate::app) fn open_terminal_link(&mut self, terminal: BufferId, target: &str) {
        let asked = self.link_asked_of(terminal, target);
        if !is_file(target) {
            return self.open_asked_address(asked);
        }
        match directory::local(target, self.terminals.host_name.as_deref()) {
            Some(path) => self.look_for_link_file(path, asked.withheld),
            None => {
                let said = format!(
                    "Not opened, not a file on this machine; copied {}",
                    shown_address(target)
                );
                self.copy_address(asked, &said);
            }
        }
    }

    /// Copies `target`, a link's of the terminal `terminal`, to the kill ring and the clipboard.
    pub(in crate::app) fn copy_terminal_link(&mut self, terminal: BufferId, target: &str) {
        let asked = self.link_asked_of(terminal, target);
        self.copy_address(asked, &format!("Copied {}", shown_address(target)));
    }

    /// `target` asked of the terminal `terminal`: a hidden target, secret and withheld as the
    /// terminal is.
    fn link_asked_of<'a>(&self, terminal: BufferId, target: &'a str) -> Asked<'a> {
        let withheld = self.link_withheld(terminal);
        Asked {
            address: target,
            hidden: true,
            directory: None,
            secret: self.link_secret(terminal),
            withheld,
            others: Others::Copied,
        }
    }

    /// Whether what is said of the terminal `terminal`'s links stays out of what agents read:
    /// unless the person let the channel read it, and its program reads no password.
    fn link_withheld(&self, terminal: BufferId) -> bool {
        let readable = (self.editor.buffer(terminal))
            .is_some_and(|buffer| buffer.agent_reads() && !buffer.is_secret());
        !readable || self.reads_password(terminal)
    }

    /// Whether a copy of the terminal `terminal`'s link is secret: the terminal is, or its
    /// program reads a password.
    fn link_secret(&self, terminal: BufferId) -> bool {
        (self.editor.buffer(terminal)).is_some_and(|buffer| buffer.is_secret())
            || self.reads_password(terminal)
    }

    /// Looks whether `path` is there, on a thread of its own, for the window selected now,
    /// unless [`MAX_LOOKS`] are under way.
    fn look_for_link_file(&mut self, path: PathBuf, withheld: bool) {
        let looks = Arc::clone(&self.terminals.link_looks.0);
        if looks.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKS {
            looks.fetch_sub(1, Ordering::AcqRel);
            return self
                .editor
                .message("Still looking for the files asked before; not looked for");
        }
        let window = self.editor.current().0.id();
        let waker = self.waker.clone();
        let held = Arc::clone(&looks);
        let spawned = std::thread::Builder::new()
            .name("oso-terminal-link-look".into())
            .spawn(move || {
                let found = match std::fs::metadata(&path) {
                    Ok(meta) => Ok(meta.is_dir()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        Err("No such file, so not opened".to_owned())
                    }
                    Err(e) => Err(format!("Cannot look at it: {e}")),
                };
                held.fetch_sub(1, Ordering::AcqRel);
                waker.send(UserEvent::TerminalLink(Looked {
                    window,
                    path,
                    withheld,
                    found,
                }));
            });
        if let Err(e) = spawned {
            looks.fetch_sub(1, Ordering::AcqRel);
            let said = format!("Cannot look for the file: cannot start a thread: {e}");
            self.editor.message(said);
        }
    }

    /// Takes in what the look for a `file:` link's file found: it opens in the next window, if
    /// the window it was asked in is still the one selected.
    pub(in crate::app) fn terminal_link_looked(&mut self, looked: Looked) {
        if self.editor.current().0.id() != looked.window {
            return;
        }
        let shown = printable(&looked.path.to_string_lossy(), MAX_SHOWN);
        match looked.found {
            Err(why) => self.say_address(format!("{why}: {shown}"), looked.withheld),
            Ok(directory) => {
                // Said before the window moves on to a file not resolved yet, which counts as
                // secret until it is, and takes an echo around it away.
                self.say_address(format!("Opened {shown}"), looked.withheld);
                self.select_window_beside();
                if directory {
                    self.open_listing_of(&looked.path, None);
                } else {
                    let path = looked.path;
                    self.editor.request_visit(path, oso_core::load::UNASKED);
                    self.serve_files();
                }
            }
        }
        self.request_redraw();
    }
}

/// Whether `target` is a `file:` URI, its scheme in any case.
fn is_file(target: &str) -> bool {
    target
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
}

#[cfg(test)]
mod tests {
    use super::is_file;

    #[test]
    fn a_file_target_is_known_by_its_scheme_in_any_case() {
        assert!(is_file("file:///tmp/a"));
        assert!(is_file("FILE://localhost/tmp/a"));
        assert!(!is_file("https://a.example/file:"));
        assert!(!is_file("fil"));
    }
}
