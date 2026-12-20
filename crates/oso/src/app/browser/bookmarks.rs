//! The bookmarks (ADR 0253, "Bookmarks"): the addresses the person bookmarked with `D` on a page,
//! each with its title and when, the newest first, kept in `browser/bookmarks` under the state
//! directory, mode `0600`. One JSON object a line, `{"address": …, "title": …, "added": <Unix
//! seconds>}`, or `{"address": …, "deleted": <Unix seconds>}` for a deletion. `*Bookmarks*`
//! shows them (`list`).
//!
//! Must not depend on: key presses, how a frame is drawn, or CEF; the pages give the address and
//! title.
//!
//! - Only `http:` and `https:` addresses of printable ASCII, of at most
//!   [`MAX_ADDRESS`](super::history::MAX_ADDRESS) bytes, with no user or password, are kept,
//!   without their fragment, as the history keeps them, and without their query when a parameter
//!   is named as a credential, as `browser/pages` keeps them ([`saved_address`]). A title is a
//!   site's text, kept as the modeline shows it, at most 256 bytes.
//! - Each address once, at its latest change: an addition or a deletion. A deletion is kept for
//!   [`TOMBSTONE_AGE`], so that another instance's write does not bring the bookmark back. At
//!   most [`MAX_BOOKMARKS`], and at most [`MAX_BYTES`] on disk.
//! - Never shown to agents: no command of the agent channel reads them, and `*Bookmarks*` is
//!   withheld. Nothing is sent anywhere.
//! - A thread of its own reads the file once at the browser's start, and writes it [`QUIET`]
//!   after the last change, whole, through a `.part`, merging what another instance wrote there.
//!   A file it could not read is never replaced, and a change then says so. The UI thread never
//!   waits, but at an exit or a restart, at most a second.

mod list;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use oso_core::buffer::BufferId;
use oso_platform::privacy::PrivateDir;
use serde_json::{Value, json};

use super::super::App;
use super::names::{note_title, one_line};
use super::saved_pages::file::saved_address;
use super::sites::Label;

/// The file's name in `browser/`.
const FILE: &str = "bookmarks";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "bookmarks.part";
/// The most bookmarks kept (ADR 0253).
const MAX_BOOKMARKS: usize = 2_000;
/// The most bytes read or written of the file.
const MAX_BYTES: u64 = 2 << 20;
/// How long a deletion is kept (ADR 0253).
const TOMBSTONE_AGE: u64 = 90 * 24 * 60 * 60;
/// How long a write waits after the last change, so that a run of changes writes once.
const QUIET: Duration = Duration::from_secs(1);

/// What the file keeps of an address: its bookmark, or its deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    address: String,
    /// The page's title when it was bookmarked; empty for a deletion.
    title: String,
    /// When it was bookmarked or deleted, in seconds since the epoch.
    time: u64,
    deleted: bool,
}

/// A bookmark, as `*Bookmarks*` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Bookmark {
    pub(super) address: String,
    pub(super) title: String,
}

/// What goes to the thread.
enum Job {
    /// A bookmark or a deletion, in place of what the address had.
    Put(Line),
    /// Answer once what was handed over before is written.
    Flush(SyncSender<()>),
}

/// The bookmarks, as the UI thread holds them.
#[derive(Default)]
pub(super) struct Bookmarks {
    /// The newest first, each address once, deletions too.
    lines: Vec<Line>,
    /// Counts the changes of `lines`, so that `*Bookmarks*` is written again only after one.
    changes: u64,
    /// What the thread read at its start, and whether it may write the file, until taken.
    read: Option<Receiver<(Vec<Line>, bool)>>,
    /// Whether the file may be written: false once the thread found one it could not read.
    writable: bool,
    jobs: Option<Sender<Job>>,
    /// `*Bookmarks*`, while its float is open.
    list: Option<list::BookmarkList>,
    /// The bookmark `k` asked to delete, while its question is open.
    asked: Option<list::Asked>,
}

impl Bookmarks {
    /// Starts the thread that reads and writes `bookmarks` in `directory`, the state directory's
    /// `browser/`. With none, as in tests, nothing is read or written.
    pub(super) fn start(directory: Option<PathBuf>) -> Self {
        let Some(directory) = directory else {
            return Self::default();
        };
        let (found, read) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("oso-browser-bookmarks".into())
            .spawn(move || run(&directory, &found, &waiting));
        match spawned {
            Ok(_) => Self {
                read: Some(read),
                writable: true,
                jobs: Some(jobs),
                ..Self::default()
            },
            Err(e) => {
                log::warn!("the bookmarks will not be kept: {e}");
                Self::default()
            }
        }
    }

    /// Takes what the thread read, once it has: this instance's changes made before stay.
    fn take_read(&mut self) {
        let Some(receiver) = &self.read else {
            return;
        };
        let (read, writable) = match receiver.try_recv() {
            Ok(read) => read,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => (Vec::new(), false),
        };
        self.read = None;
        self.writable = writable;
        let mine = std::mem::take(&mut self.lines);
        self.lines = merged(mine, read, now_s());
        self.changes += 1;
    }

    /// Whether the thread has read the file, or there is none to read.
    fn ready(&mut self) -> bool {
        self.take_read();
        self.read.is_none()
    }

    /// The bookmarks, the newest first.
    fn bookmarks(&self) -> Vec<Bookmark> {
        (self.lines.iter())
            .filter(|line| !line.deleted)
            .map(|line| Bookmark {
                address: line.address.clone(),
                title: line.title.clone(),
            })
            .collect()
    }

    /// The count of the bookmarks' changes, once the file is read: when the hosts whose icons
    /// `browser/icons` keeps may have changed (ADR 0253, "Icons").
    pub(super) fn read_changes(&mut self) -> Option<u64> {
        self.ready().then_some(self.changes)
    }

    /// The bookmarks' addresses and titles, the newest first.
    pub(super) fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        (self.lines.iter())
            .filter(|line| !line.deleted)
            .map(|line| (line.address.as_str(), line.title.as_str()))
    }

    /// The bookmarks' addresses, the newest first.
    pub(super) fn addresses(&self) -> impl Iterator<Item = &str> {
        (self.lines.iter())
            .filter(|line| !line.deleted)
            .map(|line| line.address.as_str())
    }

    /// Puts `line` in place of what its address had, here and on disk: false if the file is
    /// one the thread could not read, which it leaves as it is.
    fn put(&mut self, line: Line) -> bool {
        self.take_read();
        put(&mut self.lines, line.clone());
        self.changes += 1;
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Job::Put(line));
        }
        self.writable || self.jobs.is_none()
    }

    /// Bookmarks `address`, called `title`, first, if it is an address kept; whether it was,
    /// and whether the file may be written.
    fn add(&mut self, address: &str, title: &str) -> Option<bool> {
        let address = saved_address(address)?;
        self.take_read();
        let mut title = note_title(title);
        // A page with no title yet keeps the one bookmarked before.
        if title.is_empty()
            && let Some(before) = (self.lines.iter()).find(|line| line.address == address)
        {
            title.clone_from(&before.title);
        }
        Some(self.put(Line {
            address,
            title,
            time: now_s(),
            deleted: false,
        }))
    }

    /// Deletes the bookmark of `address`; whether the file may be written.
    fn delete(&mut self, address: &str) -> bool {
        self.put(Line {
            address: address.to_owned(),
            title: String::new(),
            time: now_s(),
            deleted: true,
        })
    }

    /// Asks the thread to write what it holds now; the answer comes once it has.
    pub(super) fn flush(&self) -> Option<Receiver<()>> {
        let (done, answer) = mpsc::sync_channel(1);
        let jobs = self.jobs.as_ref()?;
        jobs.send(Job::Flush(done)).ok().map(|()| answer)
    }
}

/// Why a page is not bookmarked, if it is not.
fn refusal(page: &super::pages::Page) -> Option<&'static str> {
    if page.agent.is_some() {
        Some("An agent's page is not bookmarked")
    } else if page.file.is_some() {
        Some("A file's page is not bookmarked")
    } else if page.withheld {
        Some("A page opened from text withheld from agents is not bookmarked")
    } else {
        None
    }
}

/// What a change says when the file could not be read, so is not written.
const NOT_KEPT: &str = "; not kept on disk: browser/bookmarks could not be read";

impl App {
    /// `browser-bookmark-page` (`D`): the page of `buffer` goes first in the bookmarks, unless it
    /// is one refused, and the echo area says so.
    pub(super) fn bookmark_page(&mut self, buffer: BufferId) {
        let page = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone)
                .map(|page| {
                    let (address, title) = page.carried();
                    (refusal(page), address.to_owned(), title.to_owned())
                })
        };
        let Some((refused, address, title)) = page else {
            return self.editor.message("Not a web page");
        };
        if let Some(refused) = refused {
            return self.editor.message(refused);
        }
        let Some(kept) = self.browser.bookmarks.add(&address, &title) else {
            return self.editor.message(
                "Not bookmarked: only http: and https: addresses of at most 2 KiB, with no user or password, are",
            );
        };
        let title = note_title(&title);
        let said = self.noticed(&named("Bookmarked ", &title, &address));
        // A person's page is withheld from agents, and so is its title (ADR 0198).
        self.editor
            .echo_withheld_text(if kept { said } else { said + NOT_KEPT });
        self.request_redraw();
    }

    /// Asks the bookmarks' thread to write them now, before oso goes or restarts: the answer
    /// comes once it has.
    pub(in crate::app) fn browser_bookmarks_flush(&mut self) -> Option<Receiver<()>> {
        self.browser.bookmarks.flush()
    }
}

/// `before`, then a bookmark's `title`, or its `address` if it has none.
fn named(before: &str, title: &str, address: &str) -> Label {
    let label = Label::default().say(before);
    if title.is_empty() {
        label.address(&one_line(address))
    } else {
        label.say(&one_line(title))
    }
}

/// Puts `line` in `lines` in place of its address's, at its place by time, the newest first.
fn put(lines: &mut Vec<Line>, line: Line) {
    lines.retain(|kept| kept.address != line.address);
    let at = lines.partition_point(|kept| kept.time > line.time);
    lines.insert(at, line);
}

/// `mine` and `theirs`, each address once at its latest change, `mine`'s on a tie, the newest
/// first; no deletion older than [`TOMBSTONE_AGE`] at `now`, and at most [`MAX_BOOKMARKS`]
/// bookmarks, the oldest left out.
fn merged(mine: Vec<Line>, theirs: Vec<Line>, now: u64) -> Vec<Line> {
    let mut all = mine;
    let mut at: HashMap<String, usize> = (all.iter().enumerate())
        .map(|(index, line)| (line.address.clone(), index))
        .collect();
    for line in theirs {
        match at.get(&line.address) {
            Some(&index) if all[index].time < line.time => all[index] = line,
            Some(_) => {}
            None => {
                at.insert(line.address.clone(), all.len());
                all.push(line);
            }
        }
    }
    let oldest = now.saturating_sub(TOMBSTONE_AGE);
    all.retain(|line| !line.deleted || line.time >= oldest);
    all.sort_by_key(|line| std::cmp::Reverse(line.time));
    let mut bookmarks = 0;
    all.retain(|line| {
        bookmarks += usize::from(!line.deleted);
        line.deleted || bookmarks <= MAX_BOOKMARKS
    });
    all
}

/// Now, in seconds since the epoch.
fn now_s() -> u64 {
    crate::sessions::spaces::stored::now_ms() / 1000
}

/// The thread: reads the file, says what it read and whether it may write it, then writes
/// the newest lines [`QUIET`] after a change, or at once when asked to flush, until the app is
/// gone. A file it could not read is never replaced.
fn run(directory: &Path, found: &Sender<(Vec<Line>, bool)>, jobs: &Receiver<Job>) {
    let (mut lines, writable) = match read(directory, now_s()) {
        Ok(lines) => (lines, true),
        Err(e) => {
            log::warn!("not reading the bookmarks, nor writing them: {e}");
            (Vec::new(), false)
        }
    };
    let _ = found.send((lines.clone(), writable));
    let mut changed = false;
    loop {
        let job = if changed {
            match jobs.recv_timeout(QUIET) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            }
        };
        match job {
            Some(Job::Put(line)) => {
                put(&mut lines, line);
                changed = true;
            }
            Some(Job::Flush(done)) => {
                write_changed(directory, &mut lines, writable, &mut changed);
                let _ = done.send(());
            }
            None => write_changed(directory, &mut lines, writable, &mut changed),
        }
    }
    write_changed(directory, &mut lines, writable, &mut changed);
}

/// Writes `lines` if they changed and the file may be written, with what another instance
/// wrote.
fn write_changed(directory: &Path, lines: &mut Vec<Line>, writable: bool, changed: &mut bool) {
    if !std::mem::take(changed) || !writable {
        return;
    }
    if let Err(e) = write(directory, lines, now_s()) {
        log::warn!("could not keep the bookmarks: {e}");
    }
}

/// What the file in `directory` holds: nothing if there is none, and an error if there is one
/// that may not be read.
fn read(directory: &Path, now: u64) -> std::io::Result<Vec<Line>> {
    let bytes = crate::sessions::record::read_file(directory, FILE, MAX_BYTES)?;
    Ok(bytes.map_or_else(Vec::new, |bytes| parse(&bytes, now)))
}

/// What the file's bytes hold, each line kept as a change is, a time later than `now` taken as
/// `now`, each address once at its latest change, the newest first.
fn parse(bytes: &[u8], now: u64) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut bad = 0;
    for line in bytes.split(|&b| b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice::<Value>(line)
            .ok()
            .and_then(|value| parse_line(&value))
        {
            Some(mut line) => {
                line.time = line.time.min(now);
                lines.push(line);
            }
            None => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} lines of the bookmarks that hold no whole bookmark");
    }
    merged(Vec::new(), lines, now)
}

/// The change a line's value holds, if it is one kept.
fn parse_line(value: &Value) -> Option<Line> {
    let address = saved_address(value.get("address")?.as_str()?)?;
    if let Some(time) = value.get("deleted").and_then(Value::as_u64) {
        return Some(Line {
            address,
            title: String::new(),
            time,
            deleted: true,
        });
    }
    Some(Line {
        address,
        title: note_title(value.get("title")?.as_str()?),
        time: value.get("added")?.as_u64()?,
        deleted: false,
    })
}

/// The line of the file for `line`.
fn text_of(line: &Line) -> String {
    if line.deleted {
        json!({ "address": line.address, "deleted": line.time })
    } else {
        json!({ "address": line.address, "title": line.title, "added": line.time })
    }
    .to_string()
}

/// Writes `lines` in `directory`, which is made private if it is missing, with the changes
/// another instance wrote there since, the newest first, up to [`MAX_BYTES`]. `lines` becomes
/// what was written. A file there that may not be read is not replaced.
fn write(directory: &Path, lines: &mut Vec<Line>, now: u64) -> std::io::Result<()> {
    let theirs = read(directory, now)?;
    let mut all = merged(std::mem::take(lines), theirs, now);
    let directory = PrivateDir::open(directory)?;
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    let mut text = String::new();
    let mut written = 0;
    for line in &all {
        let line = text_of(line);
        if text.len() + line.len() + 1 > most {
            break;
        }
        text.push_str(&line);
        text.push('\n');
        written += 1;
    }
    all.truncate(written);
    *lines = all;
    crate::sessions::record::replace_file(&directory, FILE, PART, &text)
}

#[cfg(test)]
#[path = "bookmarks_tests.rs"]
mod tests;
