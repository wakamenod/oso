//! `RET` on an address or a path written in a native session's reply (ADR 0198): the address
//! opens in the browser, the file in the next window, at the line and column written after it.
//!
//! Must not depend on: key presses; `links` finds what is written, a thread of its own,
//! `oso-transcript-look`, looks at the disk, and `opener::address` opens an address, never on
//! the UI thread.
//!
//! - **Addresses:** as `opener::address` opens any address a person asks for (ADR 0198, as
//!   amended; ADR 0120, "OSC 52 writes and links, as amended"): a plain one in oso's browser, or
//!   else a plain `https` one with the system's opener, unlogged. Any other is only said. A
//!   link's hidden target opens at once, and the echo area says it, its host whole, as ECC does
//!   (the author's choice); but a hidden `http` target, and an address whose host a browser
//!   reads as another than it shows, are copied.
//! - **Paths:** looked for as [`find`] says, in ECC's order. Only one that is there, a file or
//!   a directory, opens; when several match, a prompt offers them (`choose`), and the one
//!   picked is remembered for the session, at most [`MAX_PICKED`] of them. One outside the
//!   session's directory opens too, and the echo area says so.
//! - **A sent file's card** (ADR 0318) opens its path as a path in a reply does.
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
use oso_core::editor::Editor;
use oso_core::window::WindowId;

use crate::app::opener::address::{Asked, MAX_SHOWN, Others};
use crate::app::{App, UserEvent};
use crate::git::printable;
use crate::sessions::driver::claude::wire::images::Why;
use crate::sessions::native::links::{self, Found};
use crate::sessions::native::rows::{Kind, Row};
use crate::sessions::worker::SessionKey;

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
    /// The opener's word on a pull request's address (the pull list's `o`).
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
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
            Some(Found::Address(address)) => {
                self.visit_address(&address, false, &directory, secret);
            }
            Some(Found::Target(address)) => {
                self.visit_address(&address, true, &directory, secret);
            }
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

    /// `RET` on the card of a file a `SendUserFile` call of session `key` sent, at `written`, in
    /// `transcript` (ADR 0318): it opens as a path written in a reply does, unless a check found
    /// it on another computer, which is never looked at.
    pub(super) fn native_visit_sent(
        &mut self,
        key: SessionKey,
        written: String,
        why: Option<Why>,
        transcript: BufferId,
    ) {
        if why == Some(Why::Elsewhere) {
            return self
                .editor
                .echo_withheld_text("On another computer: not opened");
        }
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let directory = native.rows.directory().to_path_buf();
        let generation = Arc::clone(&self.hosting.natives.visits.generation);
        let live = generation.fetch_add(1, Ordering::Relaxed) + 1;
        let look = Look {
            live: (generation, live),
            written,
            line: None,
            column: None,
            called: Vec::new(),
            visited: Vec::new(),
            picked: None,
            directory,
            home: self.editor.home().map(Path::to_path_buf),
        };
        self.look_for(key, look, transcript);
    }

    /// Opens `address`, written in a reply or, if `hidden`, a link's hidden target, as
    /// `opener::address` does for every address a person asks for, as `secret` if the
    /// transcript is; what is said of it is withheld, as the transcript is.
    fn visit_address(&mut self, address: &str, hidden: bool, directory: &Path, secret: bool) {
        self.open_asked_address(Asked {
            address,
            hidden,
            directory: Some(directory),
            secret,
            withheld: true,
            others: Others::Said,
        });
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
            self.editor.error(format!(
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
            #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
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

    /// Opens `place` in the next window, and says so.
    fn open_found(&mut self, place: Place) {
        let said = opened(&place);
        say_then_go(
            self,
            |app| &mut app.editor,
            said,
            |app| app.open_found_here(place),
        );
    }

    /// Opens `place` in the selected window: a directory's listing, or the file at the line and
    /// column written after it.
    fn open_found_here(&mut self, place: Place) {
        if place.entry == Entry::Directory {
            self.open_listing_of(&place.path, None);
            return;
        }
        match place.line {
            Some(line) => self.editor.request_visit_at(
                place.path,
                oso_core::load::UNASKED,
                line,
                place.column.map_or(0, |column| column - 1),
            ),
            None => self
                .editor
                .request_visit(place.path, oso_core::load::UNASKED),
        }
        self.serve_files();
    }

    /// Selects the window after the selected one in `C-x o`'s order that is neither docked
    /// (ADR 0170) nor the side window, so never the session's own composer; or a new one below
    /// the selected one when there is none.
    pub(in crate::app) fn select_window_beside(&mut self) {
        select_beside(&mut self.editor);
    }
}

/// [`App::select_window_beside`] in `editor`.
fn select_beside(editor: &mut Editor) {
    let undocked = |_: &_, window: &oso_core::window::Window| window.docked().is_none();
    if let Err(error) = editor.other_or_split_below(undocked, true) {
        editor.error(error.to_string());
    }
}

/// Says `said` in `cx`'s editor, out of what agents read, selects the window beside, and opens
/// there what it names with `open`. Said first: a file not resolved yet counts as secret until
/// it is, and what is said around it goes when the window moves on.
fn say_then_go<C>(
    cx: &mut C,
    editor: fn(&mut C) -> &mut Editor,
    said: String,
    open: impl FnOnce(&mut C),
) {
    let editor = editor(cx);
    editor.echo_withheld_text(said);
    select_beside(editor);
    open(cx);
}

/// What the echo area says of `place` as it opens.
fn opened(place: &Place) -> String {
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
    format!("Opened {shown}{how}{outside}")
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
