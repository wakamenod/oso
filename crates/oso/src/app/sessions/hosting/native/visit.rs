//! `RET` on an address or a path written in a native session's reply (ADR 0198): the address
//! opens in the browser, the file in the next window, at the line and column written after it.
//!
//! Must not depend on: key presses; `links` finds what is written, and threads of their own,
//! `oso-transcript-look` and `oso-transcript-link`, look at the disk and start the opener, never
//! the UI thread.
//!
//! - **Addresses:** a plain `https` one opens with the system's opener, kept out of the spawn
//!   line's log, as the transcript is withheld from agents; a plain `http` one is copied, and
//!   any other is only said. A link's hidden target opens at once, and the echo area says it,
//!   its host whole, as ECC does (the author's choice).
//! - **Paths:** looked for as [`find`] says, in ECC's order. Only one that is there, a file or
//!   a directory, opens; when several match, a prompt offers them (`choose`), and the one
//!   picked is remembered for the session, at most [`MAX_PICKED`] of them. One outside the
//!   session's directory opens too, and the echo area says so.
//! - **Windows:** the file opens in the next window that is not docked (ADR 0170) nor the side
//!   window, or in a new one below when there is none, so the transcript and its composer stay in
//!   sight; once the look ends, only if the window `RET` was pressed in is still the one selected
//!   and still shows the transcript.
//! - At most [`MAX_LOOKS`] looks run at once: one a hung mount holds is not waited for, and the
//!   next keys say so.
//! - What the echo area says comes out of a buffer withheld from agents, so it stays out of the
//!   log and the channel's reads.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;

use oso_core::buffer::BufferId;
use oso_core::frame::Way;
use oso_core::window::WindowId;

use crate::app::{App, UserEvent};
use crate::git::printable;
use crate::sessions::native::links::{self, Found};
use crate::sessions::native::rows::{Kind, Row};
use crate::sessions::worker::SessionKey;

/// The longest address or path the echo area shows, a host apart, which shows whole.
const MAX_SHOWN: usize = 200;
/// The most looks for a path that run at once.
const MAX_LOOKS: usize = 4;

/// The most picks remembered, of all sessions.
const MAX_PICKED: usize = 256;

/// The looks for a path under way, the files picked for paths, and the choice to offer.
#[derive(Debug, Default)]
pub(super) struct Visits {
    running: Arc<AtomicUsize>,
    /// Moved on by each look, which stops the walks of those before.
    generation: Arc<AtomicU64>,
    /// The file picked for each path written in a session's reply.
    picked: HashMap<(SessionKey, String), PathBuf>,
    /// The files that match a path, offered in a prompt or waiting for the next `RET` on it.
    choosing: Option<Choosing>,
}

/// Files that match a path written in session `key`'s reply, `written`, for the window `RET`
/// was pressed in and the transcript it showed.
#[derive(Debug)]
struct Choosing {
    key: SessionKey,
    written: String,
    window: WindowId,
    transcript: BufferId,
    places: Vec<Place>,
    /// The prompt that offers them is open: only then does a pick open one.
    offered: bool,
}

/// What a thread of this module found.
#[derive(Debug)]
pub(crate) enum Done {
    /// The opener's word on an address.
    Said(String),
    /// Where a path written in a reply is, for the window `RET` was pressed in and the
    /// transcript it showed, or why it was not found.
    Path {
        key: SessionKey,
        written: String,
        window: WindowId,
        transcript: BufferId,
        /// How many keys the dispatcher had received when `RET` came.
        received: u64,
        found: Result<Looked, String>,
    },
}

impl App {
    /// Opens what is written at byte `column` of line `line` of native session `key`'s
    /// transcript `buffer`, if that line is a reply's. Whether it was one, said or done.
    pub(super) fn native_visit(
        &mut self,
        key: SessionKey,
        buffer: BufferId,
        line: usize,
        column: usize,
    ) -> bool {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        let Some(transcript) = self.editor.buffer(buffer) else {
            return false;
        };
        let text = transcript.text();
        let (start, end) = (text.line_start(line), text.line_end(line));
        let Some(row) = native.placed.row_at(start) else {
            return false;
        };
        let shown = &native.rows.rows()[row];
        if !matches!(shown.kind, Kind::Reply { .. }) {
            return false;
        }
        let found = (end - start <= links::MAX_LINE).then(|| {
            let drawn = text.slice(start..end).to_string();
            let first = text.offset_to_point(native.placed.start(row)).row;
            let width = native.row_width(row);
            links::in_reply(shown, line - first, &drawn, column, width)
        });
        let secret = transcript.is_secret();
        let directory = native.rows.directory().to_path_buf();
        match found.flatten() {
            None => self.editor.message("No address or file here"),
            Some(Found::Address(address)) => self.open_address(&address, &directory, secret),
            Some(Found::Path { path, line, column }) => {
                // The files that match it wait for this key: it offers them.
                if let Some(choosing) = (self.hosting.natives.visits.choosing.take())
                    .filter(|choosing| choosing.is(key, &path, (self.editor.window().id(), buffer)))
                {
                    self.offer(choosing);
                    return true;
                }
                let short = find::is_short(Path::new(&path));
                let called = if short {
                    called(native.rows.rows())
                } else {
                    Vec::new()
                };
                let visited = if short { self.visited() } else { Vec::new() };
                let visits = &self.hosting.natives.visits;
                let picked = visits.picked.get(&(key, path.clone())).cloned();
                let generation = Arc::clone(&visits.generation);
                let live = generation.fetch_add(1, Ordering::Relaxed) + 1;
                let look = Look {
                    live: (generation, live),
                    written: path,
                    line,
                    column,
                    called,
                    visited,
                    picked,
                    directory,
                    home: self.editor.home().map(Path::to_path_buf),
                };
                self.look_for(key, look, buffer);
            }
        }
        true
    }

    /// Opens `address`, written in a reply, if it is a plain `https` one; copies a plain `http`
    /// one, as `secret` if the transcript is; else only says it.
    fn open_address(&mut self, address: &str, directory: &Path, secret: bool) {
        let shown = shown_address(address);
        if !crate::vcs::pr::is_plain_link(address) {
            let plain = address
                .strip_prefix("http://")
                .is_some_and(|rest| crate::vcs::pr::is_plain_link(&format!("https://{rest}")));
            if !plain {
                return self
                    .editor
                    .echo_withheld_text(format!("Not opened, not a plain address: {shown}"));
            }
            self.editor.kill_new(address, secret);
            self.write_clipboard();
            return self
                .editor
                .echo_withheld_text(format!("Not https, so not opened; copied {shown}"));
        }
        let (url, project, waker) = (
            address.to_owned(),
            directory.to_path_buf(),
            self.waker.clone(),
        );
        let said = shown.clone();
        let spawned = thread::Builder::new()
            .name("oso-transcript-link".into())
            .spawn(move || {
                let child = oso_platform::process::open_link_unlogged(&url, Some(&project));
                let said = crate::app::opener::opened(child, &said);
                waker.send(UserEvent::TranscriptVisit(Done::Said(said)));
            });
        match spawned {
            Ok(_) => self.editor.echo_withheld_text(format!("Opening {shown}")),
            Err(e) => self
                .editor
                .echo_withheld_text(format!("Cannot open {shown}: {e}")),
        }
    }

    /// Looks for `look`'s path, written in session `key`'s reply, on a thread of its own, for
    /// the selected window, which shows `transcript`, unless [`MAX_LOOKS`] are under way.
    fn look_for(&mut self, key: SessionKey, look: Look, transcript: BufferId) {
        let looks = Arc::clone(&self.hosting.natives.visits.running);
        if looks.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKS {
            looks.fetch_sub(1, Ordering::AcqRel);
            return self
                .editor
                .message("Still looking for the files asked before; not looked for");
        }
        let window = self.editor.window().id();
        let received = self.dispatcher.received();
        let waker = self.waker.clone();
        let held = Arc::clone(&looks);
        let spawned = thread::Builder::new()
            .name("oso-transcript-look".into())
            .spawn(move || {
                let found = find(&look);
                held.fetch_sub(1, Ordering::AcqRel);
                waker.send(UserEvent::TranscriptVisit(Done::Path {
                    key,
                    written: look.written,
                    window,
                    transcript,
                    received,
                    found,
                }));
            });
        if let Err(e) = spawned {
            looks.fetch_sub(1, Ordering::AcqRel);
            self.editor.message(format!(
                "Cannot look for the file: cannot start a thread: {e}"
            ));
        }
    }

    /// The files oso's buffers visit, at most [`find::MAX_CANDIDATES`].
    fn visited(&self) -> Vec<PathBuf> {
        (self.editor.buffers())
            .filter_map(|(_, buffer)| buffer.path())
            .filter(|path| path.is_absolute())
            .take(find::MAX_CANDIDATES)
            .map(Path::to_path_buf)
            .collect()
    }

    /// Takes in what a thread of this module found.
    pub(in crate::app) fn transcript_visit_done(&mut self, done: Done) {
        match done {
            Done::Said(said) => self.editor.echo_withheld_text(said),
            Done::Path {
                key,
                written,
                window,
                transcript,
                received,
                found,
            } => {
                let here = self.editor.window();
                if here.id() != window || here.buffer() != transcript {
                    return;
                }
                match found {
                    Ok(Looked::One(place)) => self.open_found(place),
                    Ok(Looked::Several(places)) => {
                        let choosing = Choosing {
                            key,
                            written,
                            window,
                            transcript,
                            places,
                            offered: false,
                        };
                        self.offer_or_wait(choosing, received);
                    }
                    Err(said) => self.editor.echo_withheld_text(said),
                }
            }
        }
        self.request_redraw();
    }

    /// Opens `place` in the next window.
    fn open_found(&mut self, place: Place) {
        self.select_window_beside();
        if place.entry == Entry::Directory {
            self.open_listing_of(&place.path, None);
        } else {
            match place.line {
                Some(line) => self.editor.request_visit_at(
                    place.path.clone(),
                    oso_core::load::UNASKED,
                    line,
                    place.column.map_or(0, |column| column - 1),
                ),
                None => self
                    .editor
                    .request_visit(place.path.clone(), oso_core::load::UNASKED),
            }
            self.serve_files();
        }
        let how = match place.how {
            How::Written => "",
            How::Root => " (against the repository's root)",
            How::Picked => " (as picked before)",
            How::Called => " (named by this session's calls)",
            How::Visited => " (a file oso visits)",
            How::Project => " (in the project)",
            How::Outside => " (a file oso visits, outside the project)",
        };
        let outside = if place.outside {
            ", outside the session's directory"
        } else {
            ""
        };
        let shown = printable(&place.shown, MAX_SHOWN);
        self.editor
            .echo_withheld_text(format!("Opened {shown}{how}{outside}"));
    }

    /// Selects the window after the selected one in `C-x o`'s order that is neither docked
    /// (ADR 0170) nor the side window, so never the session's own composer; or a new one below
    /// the selected one when there is none.
    fn select_window_beside(&mut self) {
        let here = self.editor.window().id();
        let side = self.editor.side_window();
        let tiled: Vec<WindowId> = (self.editor.frame().windows().iter())
            .filter(|(id, regions)| {
                regions.text.rows > 0
                    && regions.text.columns > 0
                    && Some(*id) != side
                    && (self.editor.window_by_id(*id)).is_some_and(|w| w.docked().is_none())
            })
            .map(|(id, _)| *id)
            .collect();
        let next = match tiled.iter().position(|id| *id == here) {
            Some(at) => Some(tiled[(at + 1) % tiled.len()]).filter(|id| *id != here),
            None => tiled.first().copied(),
        };
        match next {
            Some(id) => self.editor.select_window(id),
            None => {
                if let Err(error) = self.editor.split_window(Way::Down, true) {
                    self.editor.message(error.to_string());
                }
            }
        }
    }
}

/// `address` for the echo area: its scheme and host whole, which say where it leads, and of
/// the rest what fits in [`MAX_SHOWN`].
fn shown_address(address: &str) -> String {
    let after = address.find("://").map_or(0, |at| at + 3);
    let host = address[after..]
        .find(['/', '?', '#'])
        .map_or(address.len(), |at| after + at);
    let head = printable(&address[..host], usize::MAX);
    let room = MAX_SHOWN.saturating_sub(head.chars().count()).max(16);
    head + &printable(&address[host..], room)
}

/// The paths the calls of `rows` named, as they named them, the newest first, each once, at
/// most [`MAX_CALLED`].
fn called(rows: &[Row]) -> Vec<String> {
    let mut seen = HashSet::new();
    let named = rows.iter().rev().flat_map(|row| match &row.kind {
        Kind::Tools(tools) => tools.iter().rev(),
        _ => [].iter().rev(),
    });
    named
        .filter_map(|tool| tool.input.path.as_deref())
        .filter(|path| seen.insert(*path))
        .take(find::MAX_CANDIDATES)
        .map(str::to_owned)
        .collect()
}

mod choose;
mod find;

use find::{Entry, How, Look, Looked, Place, find};

#[cfg(test)]
mod tests;
