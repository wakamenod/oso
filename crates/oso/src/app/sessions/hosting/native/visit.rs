//! `RET` on an address or a path written in a native session's reply (ADR 0198): the address
//! opens in the browser, the file in the next window, at the line and column written after it.
//!
//! Must not depend on: key presses; `links` finds what is written, and threads of their own,
//! `oso-transcript-look` and `oso-transcript-link`, look at the disk and start the opener, never
//! the UI thread.
//!
//! - **Addresses:** in a build with the browser, a plain `https` or `http` one opens in oso's
//!   browser (ADR 0206), in a new page buffer in a window split off the transcript's, the
//!   selection staying (ADR 0198, as amended); a site for Brave opens there. Else a plain
//!   `https` one opens with the system's opener, kept out of the spawn line's log, as the
//!   transcript is withheld from agents, and a plain `http` one is copied. Any other is only
//!   said. A link's hidden target opens at once, and the echo area says it, its host whole, as
//!   ECC does (the author's choice); but a hidden `http` target, and an address whose host a
//!   browser reads as another than it shows ([`act`]), are copied.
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

    /// Opens `address`, written in a reply or, if `hidden`, a link's hidden target, as
    /// [`act`] says: as `open_address` does, else copies it, as `secret` if the transcript is,
    /// or only says it.
    fn visit_address(&mut self, address: &str, hidden: bool, directory: &Path, secret: bool) {
        let shown = shown_address(address);
        match act(address, hidden) {
            Act::Open(plain) => self.open_address(address, shown, plain, directory, secret),
            Act::Copy(why) => self.copy_address(address, &format!("{why}; copied {shown}"), secret),
            Act::Say => self
                .editor
                .echo_withheld_text(format!("Not opened, not a plain address: {shown}")),
        }
    }

    /// Puts `address` in the kill ring and the clipboard, as `secret` if the transcript is, and
    /// says `said`.
    fn copy_address(&mut self, address: &str, said: &str, secret: bool) {
        self.editor.kill_new(address, secret);
        self.write_clipboard();
        self.editor.echo_withheld_text(said);
    }

    /// Opens `address`, a plain `http` or `https` one, in oso's browser, in a window split off
    /// the transcript's, the selection staying (ADR 0206); a site for Brave opens there.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    fn open_address(
        &mut self,
        address: &str,
        shown: String,
        // Each scheme opens alike, and no process starts nor is anything copied here.
        _: Plain,
        _: &Path,
        _: bool,
    ) {
        self.open_page_in_split(
            address.to_owned(),
            crate::app::browser::Echo::Withheld,
            Some(format!("Opening {shown}")),
        );
    }

    /// Opens `address`, a plain `https` one, with the system's opener; copies a plain `http`
    /// one, as `secret` if the transcript is.
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    fn open_address(
        &mut self,
        address: &str,
        shown: String,
        plain: Plain,
        directory: &Path,
        secret: bool,
    ) {
        if plain == Plain::Http {
            let said = format!("Not https, so not opened; copied {shown}");
            return self.copy_address(address, &said, secret);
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

/// What `RET` does with an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Opens it, a plain one of this scheme.
    Open(Plain),
    /// Copies it, which opening is not for, and says why.
    Copy(&'static str),
    /// Only says it: not a plain address.
    Say,
}

/// What `RET` does with `address`, a link's hidden target if `hidden`: a plain one opens, but
/// a hidden `http` target, which could reach this machine or its network with no address shown
/// first, and one whose host a browser would read as another than it shows, which are copied.
fn act(address: &str, hidden: bool) -> Act {
    let Some(plain) = plain(address) else {
        return Act::Say;
    };
    if hidden && plain == Plain::Http {
        Act::Copy("A link's hidden http target is not opened")
    } else if unclear_host(address) {
        Act::Copy("Its host does not read plainly, so not opened")
    } else {
        Act::Open(plain)
    }
}

/// Whether the host of `address`, a plain one, is one a browser reads as another than it
/// shows: one with a `%` escape, or a number but four decimal parts each at most 255 with no
/// leading zero, as `http://2130706433/` or `http://0x7f.1/`, which are `127.0.0.1`.
fn unclear_host(address: &str) -> bool {
    let rest = address.split_once("://").map_or("", |(_, rest)| rest);
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host = host.split_once(':').map_or(host, |(host, _)| host);
    if host.contains('%') {
        return true;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    let parts: Vec<&str> = host.split('.').collect();
    // A browser reads a host as an IPv4 address when its last part is a number: decimal, octal
    // or `0x` hexadecimal.
    let number = |part: &str| {
        part.bytes().all(|b| b.is_ascii_digit()) && !part.is_empty()
            || part.get(..2).is_some_and(|x| x.eq_ignore_ascii_case("0x"))
    };
    if !parts.last().is_some_and(|last| number(last)) {
        return false;
    }
    let decimal = |part: &&str| {
        (1..=3).contains(&part.len())
            && part.bytes().all(|b| b.is_ascii_digit())
            && (part.len() == 1 || !part.starts_with('0'))
            && part.parse::<u16>().is_ok_and(|n| n <= 255)
    };
    !(parts.len() == 4 && parts.iter().all(decimal))
}

/// A plain address's scheme: `https`, or `http`, which is plain as its `https` twin would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plain {
    Https,
    Http,
}

/// Whether `address` is a plain one, as `open_link` takes it, and of which scheme.
fn plain(address: &str) -> Option<Plain> {
    if crate::vcs::pr::is_plain_link(address) {
        return Some(Plain::Https);
    }
    address
        .strip_prefix("http://")
        .is_some_and(|rest| crate::vcs::pr::is_plain_link(&format!("https://{rest}")))
        .then_some(Plain::Http)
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
