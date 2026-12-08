//! `browser/pages` itself (ADR 0253, "Pages kept over a quit"): what an address keeps, a
//! page's line, the caps, and the thread that reads the file once and writes it.
//!
//! Must not depend on: the app, the pages or CEF; pages as the file keeps them in and out.

use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::time::Duration;

use oso_platform::privacy::PrivateDir;
use serde_json::{Value, json};

use super::super::favicons::hosts::{Handed, IconFile};
use super::super::names::note_title;
use crate::carry::icons::IconEntry;

/// The file's name in `browser/`.
const FILE: &str = "pages";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "pages.part";
/// The most pages kept.
pub(super) const MAX_PAGES: usize = 500;
/// The most bytes read or written of the file.
const MAX_BYTES: u64 = 1 << 20;
/// How long a write waits after the last change, so that a run of changes writes once.
const QUIET: Duration = Duration::from_secs(1);
/// The most sides a page keeps, and the longest key of one, as a restart carries them.
const MAX_OWNERS: usize = 64;
const MAX_KEY: usize = 64;
/// The query parameters named as credentials, matched whole and without regard to case: an
/// address with one is kept without its query (Q18).
const CREDENTIALS: &[&str] = &[
    "code",
    "state",
    "token",
    "access_token",
    "id_token",
    "refresh_token",
    "auth",
    "key",
    "api_key",
    "apikey",
    "password",
    "pass",
    "secret",
    "sig",
    "signature",
    "session",
    "sid",
    "ticket",
];
/// The starts of parameter names that are credentials too.
const CREDENTIAL_STARTS: &[&str] = &["x-amz-", "x-goog-", "oauth_"];

/// A page as the file keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Saved {
    pub(super) address: String,
    pub(super) title: String,
    /// Its sides' keys (`AreaSide::key`), first the first.
    pub(super) owners: Vec<String>,
    /// When it was used last, in seconds since the epoch.
    pub(super) used: u64,
}

/// What goes to the thread.
pub(super) enum Job {
    /// The pages to keep, written [`QUIET`] after the last.
    Pages(Vec<Saved>),
    /// The pages to keep, written at once.
    Now(Vec<Saved>),
    /// Answer once what was handed over before is written.
    Flush(SyncSender<()>),
    /// The hosts `browser/icons` keeps and their icons, written with the pages (ADR 0253).
    Icons(Handed),
}

/// What the thread says back, for `*Messages*`.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Said {
    /// This many pages, used least recently, were left out of the last write.
    LeftOut(usize),
    /// A file that could not be read was replaced.
    Replaced,
}

/// What the thread read: the pages, and whether the file could be read.
pub(super) type Read = (Vec<Saved>, bool);

/// `address` as the file keeps it, if it keeps it: as the history keeps an address, and
/// without its query when a parameter there is named as a credential.
pub(in crate::app::browser) fn saved_address(address: &str) -> Option<String> {
    let kept = super::super::history::entry(address, "", 0)?.address;
    match kept.split_once('?') {
        Some((path, query)) if query.split(['&', ';']).any(credential) => Some(path.to_owned()),
        _ => Some(kept),
    }
}

/// Whether the query parameter `parameter`, `name=value` or `name`, is named as a credential,
/// its name read with its `%XX`s decoded and without regard to case.
fn credential(parameter: &str) -> bool {
    let name = parameter.split('=').next().unwrap_or("");
    let name = decoded(name).to_ascii_lowercase();
    CREDENTIALS.contains(&name.as_str())
        || (CREDENTIAL_STARTS.iter()).any(|start| name.starts_with(start))
}

/// `name` with its `%XX`s decoded, as bytes; one that is not a whole `%XX` stays as it is.
fn decoded(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        let pair = (bytes.get(at + 1).copied().and_then(hex))
            .zip(bytes.get(at + 2).copied().and_then(hex));
        match (bytes[at], pair) {
            (b'%', Some((high, low))) => {
                // Two hex digits make one byte.
                out.push(u8::try_from(high * 16 + low).unwrap_or(0));
                at += 3;
            }
            (b, _) => {
                out.push(b);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The thread: reads the file and `browser/icons` and says what it read, then writes the
/// newest pages and icons [`QUIET`] after a change, or at once when asked, until the app is
/// gone.
pub(super) fn run(
    directory: &Path,
    (found, icons_found): (&Sender<Read>, &Sender<Vec<IconEntry>>),
    jobs: &Receiver<Job>,
    tell: &Sender<Said>,
) {
    let (icons, read_icons) = IconFile::read(directory);
    let _ = icons_found.send(read_icons);
    let readable = match read(directory) {
        Ok(pages) => {
            let _ = found.send((pages, true));
            true
        }
        Err(e) => {
            log::warn!("not reading the browser's saved pages: {e}");
            let _ = found.send((Vec::new(), false));
            false
        }
    };
    let mut writer = Writer {
        readable,
        left_out: 0,
        icons,
    };
    let mut waiting: Option<Vec<Saved>> = None;
    loop {
        let job = if waiting.is_some() || writer.icons.dirty() {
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
            Some(Job::Pages(pages)) => waiting = Some(pages),
            Some(Job::Now(pages)) => {
                waiting = Some(pages);
                writer.write(directory, &mut waiting, tell);
            }
            Some(Job::Flush(done)) => {
                writer.write(directory, &mut waiting, tell);
                let _ = done.send(());
            }
            Some(Job::Icons(handed)) => writer.icons.hand(handed),
            None => writer.write(directory, &mut waiting, tell),
        }
    }
    writer.write(directory, &mut waiting, tell);
}

/// What the thread knows of its writes.
struct Writer {
    /// The file was read, or replaced since.
    readable: bool,
    /// How many pages the last write left out.
    left_out: usize,
    /// `browser/icons`, written in the same passes.
    icons: IconFile,
}

impl Writer {
    /// Writes the pages `waiting`, if any, and says what `*Messages*` is to.
    fn write(&mut self, directory: &Path, waiting: &mut Option<Vec<Saved>>, tell: &Sender<Said>) {
        self.icons.write(directory);
        let Some(pages) = waiting.take() else {
            return;
        };
        let (text, left_out) = capped(&pages);
        let written = PrivateDir::open(directory)
            .and_then(|private| crate::sessions::record::replace_file(&private, FILE, PART, &text));
        if let Err(e) = written {
            log::warn!("could not keep the browser's pages: {e}");
            return;
        }
        if !std::mem::replace(&mut self.readable, true) {
            let _ = tell.send(Said::Replaced);
        }
        if left_out != std::mem::replace(&mut self.left_out, left_out) && left_out > 0 {
            let _ = tell.send(Said::LeftOut(left_out));
        }
    }
}

/// The file's text for `pages`, the most recently used first: at most [`MAX_PAGES`] lines and
/// [`MAX_BYTES`], and how many pages, used least recently, were left out.
fn capped(pages: &[Saved]) -> (String, usize) {
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    let mut text = String::new();
    let mut written = 0;
    for page in pages.iter().take(MAX_PAGES) {
        let line = line(page);
        if text.len() + line.len() + 1 > most {
            break;
        }
        text.push_str(&line);
        text.push('\n');
        written += 1;
    }
    (text, pages.len() - written)
}

/// `page`'s line in the file.
fn line(page: &Saved) -> String {
    json!({
        "address": page.address,
        "title": page.title,
        "owners": page.owners,
        "used": page.used,
    })
    .to_string()
}

/// The pages the file in `directory` holds: none if there is none, and an error if there is
/// one that may not be read.
fn read(directory: &Path) -> std::io::Result<Vec<Saved>> {
    let bytes = crate::sessions::record::read_file(directory, FILE, MAX_BYTES)?;
    Ok(bytes.map_or_else(Vec::new, |bytes| parse(&bytes)))
}

/// The pages a file's bytes hold, each as a page keeps it, the most recently used first, at
/// most [`MAX_PAGES`].
fn parse(bytes: &[u8]) -> Vec<Saved> {
    let mut pages = Vec::new();
    let mut bad = 0;
    for line in bytes.split(|&b| b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let page = serde_json::from_slice::<Value>(line)
            .ok()
            .and_then(|value| parse_page(&value));
        match page {
            Some(page) => pages.push(page),
            None => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} lines of the browser's saved pages that hold no whole page");
    }
    pages.sort_by_key(|page| std::cmp::Reverse(page.used));
    pages.truncate(MAX_PAGES);
    pages
}

/// The page a line's value holds, if it is one kept.
fn parse_page(value: &Value) -> Option<Saved> {
    let owners: Vec<String> = (value.get("owners")?.as_array()?.iter())
        .filter_map(Value::as_str)
        .filter(|key| key.len() <= MAX_KEY)
        .take(MAX_OWNERS)
        .map(str::to_owned)
        .collect();
    Some(Saved {
        address: saved_address(value.get("address")?.as_str()?)?,
        title: note_title(value.get("title")?.as_str()?),
        owners,
        used: value.get("used")?.as_u64()?,
    })
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
