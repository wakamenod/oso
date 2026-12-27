//! Searching a project's files, or the text of one open file, for a list of results (ADR 0368):
//! whole lines, and a file open with unsaved edits as its buffer has it.
//!
//! Must not depend on: `app`, winit or the UI thread; the caller supplies the wake-up, and this
//! reads the files a walk hands it.
//!
//! - Each search has a thread of its own, `oso-results`, and searchers that end with it: a list is
//!   asked for by a key, not at each letter typed.
//! - It walks and reads as a prompt's search does, with its rules and limits, and it stops as one
//!   does once its list's generation has moved on; then it sends nothing.
//! - The lines found are held to [`MAX_RESULTS_TEXT`] bytes of text in all. The page they make is
//!   built here, and sent once, whole.
//! - One open file's lines are searched for in its buffer's text, and no file is read. With nothing
//!   typed, every line that is not empty is listed.
//! - A language server's places are read by their lines (`placed`), and nothing is walked.
//! - The lines of a file that is not UTF-8 or holds a NUL are listed, and may not be edited.
//! - Nothing here logs what is searched for or found.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use oso_core::buffer::{BufferId, FileStamp};
use oso_core::editor::{
    LineHasher, ListedText, MAX_RESULTS_TEXT, ProjectSearchRequest, ResultLine, ResultsHeading,
    ResultsPage, ResultsSearch, UnsavedText,
};
use oso_core::rope::{Chunks, Rope};

use super::files::{Search, Searcher, searchers};
use super::placed::page_of_places;
use super::{Grep, Leads, Outcome, walk_and_search};
use crate::walk::{holds_home, real_home};

/// The page a list's search built. `Debug` gives its generation only.
pub struct ResultsFound {
    pub buffer: BufferId,
    pub generation: u64,
    pub page: ResultsPage,
}

impl fmt::Debug for ResultsFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResultsFound")
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// What a file is by its metadata, as the loader records it, so that a buffer's file can be compared
/// with it. The app hands over the loader's own, as it does [`Leads`].
pub type Stamp = fn(&fs::Metadata) -> io::Result<FileStamp>;

/// Hands a page to the event loop; `false` once it is gone.
pub(super) type SendPage = Arc<dyn Fn(ResultsFound) -> bool + Send + Sync>;

/// What a search that keeps whole lines has beside another: the texts it reads in place of their
/// files, by path, and the bytes of text it has taken.
pub(super) struct Whole {
    unsaved: HashMap<Box<str>, UnsavedText>,
    taken: AtomicUsize,
    hasher: LineHasher,
    stamp: Stamp,
}

impl Whole {
    /// For a text searched alone, in place of no file.
    pub(super) fn alone(hasher: LineHasher, stamp: Stamp) -> Self {
        Self {
            unsaved: HashMap::new(),
            taken: AtomicUsize::new(0),
            hasher,
            stamp,
        }
    }

    /// Keeps those of `unsaved` under `root`, by its real place or as it is spelled.
    fn new(root: &Path, unsaved: &[UnsavedText], hasher: LineHasher, stamp: Stamp) -> Self {
        let real = fs::canonicalize(root).ok();
        let from_root = |text: &UnsavedText| {
            let under = |root: &Path| Some(text.place.strip_prefix(root).ok()?.to_str()?.into());
            real.as_deref().and_then(under).or_else(|| under(root))
        };
        Self {
            unsaved: (unsaved.iter())
                .filter_map(|text| Some((from_root(text)?, text.clone())))
                .collect(),
            taken: AtomicUsize::new(0),
            hasher,
            stamp,
        }
    }

    /// What `metadata` says a file is.
    pub(super) fn stamp(&self, metadata: &fs::Metadata) -> io::Result<FileStamp> {
        (self.stamp)(metadata)
    }

    pub(super) fn hasher(&self) -> &LineHasher {
        &self.hasher
    }

    /// The text to read in place of the file at `path`, if it is open with unsaved edits.
    pub(super) fn unsaved(&self, path: &str) -> Option<&UnsavedText> {
        self.unsaved.get(path)
    }

    /// Whether `line` may be kept: within [`MAX_RESULTS_TEXT`] for the whole search.
    pub(super) fn may_keep(&self, line: &ResultLine) -> bool {
        self.taken.fetch_add(line.cost(), Ordering::Relaxed) + line.cost() <= MAX_RESULTS_TEXT
    }
}

/// Reads a rope's text.
pub(super) struct RopeReader<'a> {
    chunks: Chunks<'a>,
    rest: &'a [u8],
}

impl<'a> RopeReader<'a> {
    pub(super) fn new(text: &'a Rope) -> Self {
        Self {
            chunks: text.chunks(),
            rest: &[],
        }
    }
}

impl Read for RopeReader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.rest.is_empty() {
            match self.chunks.next() {
                Some(chunk) => self.rest = chunk.as_bytes(),
                None => return Ok(0),
            }
        }
        self.rest.read(out)
    }
}

/// A reader that tells whether what it read is text: a file that is not UTF-8 or holds a NUL
/// cannot be saved.
pub(super) struct Watched<'a> {
    inner: &'a mut dyn Read,
    /// The bytes read last that begin a character and do not end it.
    begun: Vec<u8>,
    broken: bool,
}

impl<'a> Watched<'a> {
    pub(super) fn new(inner: &'a mut dyn Read) -> Self {
        Self {
            inner,
            begun: Vec::new(),
            broken: false,
        }
    }

    /// Whether something read is not UTF-8, or a NUL.
    pub(super) fn broken(&self) -> bool {
        self.broken
    }

    fn look_at(&mut self, mut read: &[u8]) {
        self.broken = read.contains(&0);
        // A character begun before ends within three bytes.
        while !self.begun.is_empty() && !self.broken {
            let Some((&next, rest)) = read.split_first() else {
                return;
            };
            self.begun.push(next);
            read = rest;
            match std::str::from_utf8(&self.begun) {
                Ok(_) => self.begun.clear(),
                Err(error) => self.broken = error.error_len().is_some(),
            }
        }
        if let Err(error) = std::str::from_utf8(read) {
            if error.error_len().is_some() {
                self.broken = true;
            } else {
                self.begun.extend_from_slice(&read[error.valid_up_to()..]);
            }
        }
    }
}

impl Read for Watched<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(out)?;
        if read == 0 && !out.is_empty() {
            self.broken |= !self.begun.is_empty();
        } else if !self.broken {
            self.look_at(&out[..read]);
        }
        Ok(read)
    }
}

impl Grep {
    /// The same, handing each list's page to `send`.
    pub fn with_results(
        self,
        stamp: Stamp,
        send: impl Fn(ResultsFound) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            results: Arc::new(send),
            stamp,
            ..self
        }
    }

    /// Searches as `search` asks, on a thread of its own, and sends its page. If the thread cannot
    /// start, the page is empty and says that not everything was searched.
    pub fn list(&self, search: ResultsSearch) {
        let (buffer, generation) = (search.buffer, search.generation);
        let (home, send) = (self.home.clone(), Arc::clone(&self.results));
        let found = (self.leads, self.stamp);
        let search = Arc::new(search);
        let ours = Arc::clone(&search);
        let spawned = thread::Builder::new()
            .name("oso-results".into())
            .spawn(move || {
                let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    page_of(&ours, home.as_deref(), found)
                }));
                let page = built.unwrap_or_else(|_| {
                    log::warn!("a list's search panicked");
                    Some(page(&ours, Vec::new(), true))
                });
                if let Some(page) = page {
                    send(ResultsFound {
                        buffer,
                        generation,
                        page,
                    });
                }
            });
        if spawned.is_err() {
            log::warn!("a list's searching thread could not start");
            (self.results)(ResultsFound {
                buffer,
                generation,
                page: page(&search, Vec::new(), true),
            });
        }
    }
}

/// The page of `lines`, which `search` found.
fn page(search: &ResultsSearch, lines: Vec<ResultLine>, cut: bool) -> ResultsPage {
    let left_out = search.places.as_ref().map_or(0, |places| places.left_out);
    page_without(search, lines, cut, left_out)
}

/// The same, `left_out` of whose places are in files that may hold secrets.
pub(super) fn page_without(
    search: &ResultsSearch,
    lines: Vec<ResultLine>,
    cut: bool,
    left_out: usize,
) -> ResultsPage {
    let heading = ResultsHeading {
        input: search.input.as_deref(),
        project: &search.name,
        cut,
        places: (search.places.as_ref()).map(|places| (places.kind, left_out)),
    };
    ResultsPage::new(&heading, lines, &search.query)
}

/// The request of `search`, as a prompt's search has one.
pub(super) fn request(search: &ResultsSearch) -> ProjectSearchRequest {
    ProjectSearchRequest {
        generation: search.generation,
        root: search.root.clone(),
        query: Arc::clone(&search.query),
        live: Arc::clone(&search.live),
        narrow: None,
    }
}

/// The page of the lines of `file` that `search` finds: `None` if another took its place.
fn page_of_file(search: &ResultsSearch, file: &ListedText, stamp: Stamp) -> Option<ResultsPage> {
    let whole = Whole::alone(search.hasher.clone(), stamp);
    let running = Search::whole(request(search), whole);
    let lines = Searcher::default().run_text(&running, file);
    let cut = [&running.full, &running.incomplete];
    let cut = cut.iter().any(|flag| flag.load(Ordering::Relaxed));
    (running.newest()).then(|| page(search, lines, cut))
}

/// Runs `search` and builds its page: `None` if another took its place.
fn page_of(
    search: &ResultsSearch,
    home: Option<&Path>,
    (leads, stamp): (Leads, Stamp),
) -> Option<ResultsPage> {
    if let Some(places) = &search.places {
        return page_of_places(search, places, home, (leads, stamp));
    }
    if let Some(file) = &search.file {
        return page_of_file(search, file, stamp);
    }
    let home = real_home(home);
    if holds_home(&search.root, home.as_deref()) {
        return Some(page(search, Vec::new(), true));
    }
    let whole = Whole::new(&search.root, &search.unsaved, search.hasher.clone(), stamp);
    let running = Arc::new(Search::whole(request(search), whole));
    let tasks = searchers();
    let cut = Cell::new(false);
    let outcome = walk_and_search(
        &running,
        (home.as_deref(), leads),
        tasks.as_ref(),
        &|found| {
            if let Some(end) = found.end {
                cut.set(end.cut);
            }
            true
        },
    );
    let Outcome::Ended(_) = outcome else {
        return None;
    };
    let lines = std::mem::take(&mut running.collected().lines);
    Some(page(search, lines, cut.get()))
}

#[cfg(test)]
#[path = "whole_tests.rs"]
mod tests;
