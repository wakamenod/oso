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
//! - **Paths:** `~/` and an absolute path are taken as written; a relative one against the
//!   session's directory, then its repository's root as `project::detect` finds it, then, if it
//!   has no `..`, as the end of a file or directory the session's calls named, the newest
//!   first. Only one that is there, a file or a directory, opens. A path on another computer, an
//!   automounter's (`/net`, macOS's `/Network`) or a device's is never looked at. One outside the
//!   session's directory opens too, and the echo area says so.
//! - **Windows:** the file opens in the next window that is not docked (ADR 0170) nor the side
//!   window, or in a new one below when there is none, so the transcript and its composer stay in
//!   sight; once the look ends, only if the window `RET` was pressed in is still the one selected
//!   and still shows the transcript.
//! - At most [`MAX_LOOKS`] looks run at once: one a hung mount holds is not waited for, and the
//!   next keys say so.
//! - What the echo area says comes out of a buffer withheld from agents, so it stays out of the
//!   log and the channel's reads.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use oso_core::buffer::BufferId;
use oso_core::frame::Way;
use oso_core::window::WindowId;

use crate::app::dired::lexically_clean;
use crate::app::{App, UserEvent};
use crate::git::printable;
use crate::sessions::native::links::{self, Found};
use crate::sessions::native::rows::{Kind, Row};
use crate::sessions::worker::SessionKey;

/// The most paths of a session's calls a path written short is matched against, the newest.
const MAX_CALLED: usize = 4096;
/// The longest address or path the echo area shows, a host apart, which shows whole.
const MAX_SHOWN: usize = 200;
/// The most looks for a path that run at once.
const MAX_LOOKS: usize = 4;

/// The looks for a path under way.
#[derive(Debug, Default)]
pub(super) struct Looks(Arc<AtomicUsize>);

/// What a thread of this module found.
#[derive(Debug)]
pub(crate) enum Done {
    /// The opener's word on an address.
    Said(String),
    /// Where a path written in a reply is, for the window `RET` was pressed in and the
    /// transcript it showed, or why it was not found.
    Path {
        window: WindowId,
        transcript: BufferId,
        found: Result<Place, String>,
    },
}

/// A file or directory a path written in a reply names.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Place {
    path: PathBuf,
    /// From 1, as written.
    line: Option<usize>,
    column: Option<usize>,
    entry: Entry,
    how: How,
    /// It is not under the session's directory.
    outside: bool,
    /// What the echo area names it: relative to the session's directory under it, else whole.
    shown: String,
}

/// What is at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    File,
    Directory,
}

/// Where a path written in a reply was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// As written, or against the session's directory.
    Written,
    /// Against the session's repository's root.
    Root,
    /// As the end of a path the session's calls named.
    Called,
}

/// A path written in a reply, and what to look at for it.
struct Look {
    written: String,
    line: Option<usize>,
    column: Option<usize>,
    directory: PathBuf,
    home: Option<PathBuf>,
    /// The paths the session's calls named, as they named them, the newest first.
    called: Vec<String>,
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
                let short = Path::new(&path)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
                let called = if short {
                    called(native.rows.rows())
                } else {
                    Vec::new()
                };
                let look = Look {
                    written: path,
                    line,
                    column,
                    called,
                    directory,
                    home: self.editor.home().map(Path::to_path_buf),
                };
                self.look_for(look, buffer);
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

    /// Looks for `look`'s path on a thread of its own, for the selected window, which shows
    /// `transcript`, unless [`MAX_LOOKS`] are under way.
    fn look_for(&mut self, look: Look, transcript: BufferId) {
        let looks = Arc::clone(&self.hosting.natives.looks.0);
        if looks.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKS {
            looks.fetch_sub(1, Ordering::AcqRel);
            return self
                .editor
                .message("Still looking for the files asked before; not looked for");
        }
        let window = self.editor.window().id();
        let waker = self.waker.clone();
        let held = Arc::clone(&looks);
        let spawned = thread::Builder::new()
            .name("oso-transcript-look".into())
            .spawn(move || {
                let found = find(&look);
                held.fetch_sub(1, Ordering::AcqRel);
                waker.send(UserEvent::TranscriptVisit(Done::Path {
                    window,
                    transcript,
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

    /// Takes in what a thread of this module found.
    pub(in crate::app) fn transcript_visit_done(&mut self, done: Done) {
        match done {
            Done::Said(said) => self.editor.echo_withheld_text(said),
            Done::Path {
                window,
                transcript,
                found,
            } => {
                let here = self.editor.window();
                if here.id() != window || here.buffer() != transcript {
                    return;
                }
                match found {
                    Ok(place) => self.open_found(place),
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
            How::Called => " (named by this session's calls)",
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
        .take(MAX_CALLED)
        .map(str::to_owned)
        .collect()
}

/// Where `look`'s path is: the first place that has it, as [`Place`] says, or why none did.
fn find(look: &Look) -> Result<Place, String> {
    let written = look.written.as_str();
    let shown = printable(written, MAX_SHOWN);
    if elsewhere(Path::new(written)) {
        return Err(format!("Not looked for, not on this computer: {shown}"));
    }
    let place = |path: PathBuf, how, entry| Place {
        outside: !path.starts_with(&look.directory),
        shown: (path.strip_prefix(&look.directory))
            .ok()
            .filter(|relative| !relative.as_os_str().is_empty())
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned(),
        path,
        line: look.line,
        column: look.column,
        entry,
        how,
    };
    let rooted = match written.strip_prefix("~/") {
        Some(rest) => match look.home.as_deref().filter(|home| home.is_absolute()) {
            Some(home) => Some(home.join(rest)),
            None => return Err(format!("No home directory for {shown}")),
        },
        None => Path::new(written)
            .is_absolute()
            .then(|| PathBuf::from(written)),
    };
    if let Some(path) = rooted {
        let path = clean(&path);
        return match there(&path) {
            Some(entry) => Ok(place(path, How::Written, entry)),
            None => Err(format!("No such file: {shown} (looked as written)")),
        };
    }
    let mut looked = vec!["the session's directory"];
    let path = clean(&look.directory.join(written));
    if let Some(entry) = there(&path) {
        return Ok(place(path, How::Written, entry));
    }
    let found = crate::project::detect(
        &look.directory.join(".oso-visit"),
        look.home.as_deref(),
        &[],
    );
    if let Some(root) = found
        .map(|found| found.root.path)
        .filter(|root| *root != look.directory)
    {
        looked.push("its repository's root");
        let path = clean(&root.join(written));
        if let Some(entry) = there(&path) {
            return Ok(place(path, How::Root, entry));
        }
    }
    let end = Path::new(written);
    let short = end
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if short {
        looked.push("the paths this session's calls named");
        let end: PathBuf = (end.components())
            .filter(|part| *part != Component::CurDir)
            .collect();
        for named in &look.called {
            let path = clean(&look.directory.join(named));
            if path.ends_with(&end)
                && let Some(entry) = there(&path)
            {
                return Ok(place(path, How::Called, entry));
            }
        }
    }
    Err(format!(
        "No such file: {shown} (looked in {})",
        looked.join(", ")
    ))
}

/// What is at `path`, a file or a directory, or `None`: never a path on another computer, an
/// automounter's or a device's, which is not looked at, nor anything else.
fn there(path: &Path) -> Option<Entry> {
    if elsewhere(path) {
        return None;
    }
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.is_dir() {
        Some(Entry::Directory)
    } else {
        metadata.is_file().then_some(Entry::File)
    }
}

/// Whether `path` leads to another computer or a device: `//host`, `\\host`, a prefix other
/// than a drive's, an automounter's `/net` or macOS's `/Network`, on Windows a device's name.
fn elsewhere(path: &Path) -> bool {
    let text = path.as_os_str().to_string_lossy();
    let prefix = match path.components().next() {
        Some(Component::Prefix(prefix)) => Some(prefix.kind()),
        _ => None,
    };
    let mut normal = path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    });
    let mounted = path.has_root() && normal.next().is_some_and(|first| automounted(&first));
    let device = cfg!(windows)
        && path.components().any(|part| match part {
            Component::Normal(name) => device_name(&name.to_string_lossy()),
            _ => false,
        });
    far_start(&text, prefix) || mounted || device
}

/// Whether a path that starts with `text`, its prefix `prefix` as Windows parses it, names
/// another computer or a device: any prefix but a drive's, and else `//` or `\\`. A drive's
/// verbatim one, `\\?\C:\`, as `canonicalize` gives on Windows, is this computer's.
fn far_start(text: &str, prefix: Option<Prefix<'_>>) -> bool {
    match prefix {
        Some(Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => false,
        Some(_) => true,
        None => text.starts_with("//") || text.starts_with("\\\\"),
    }
}

/// Whether a root directory named `first` is an automounter's, which looks up whatever host
/// the next part names: `/net` on macOS and Linux, `/Network` on macOS.
fn automounted(first: &str) -> bool {
    first == "net" || (cfg!(target_os = "macos") && first == "Network")
}

/// Whether `name` is a Windows device's: `CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9` or
/// `LPT0`–`LPT9`, in any case, with any extension.
fn device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit())
}

/// `path`, absolute, with its `.` gone and each `..` taking the part before it.
fn clean(path: &Path) -> PathBuf {
    lexically_clean(path, Path::new("/"))
}

#[cfg(test)]
mod tests;
