//! The lines a list takes by their places, such as a language server's references, rather than by
//! what they hold (ADR 0368, step 6).
//!
//! Must not depend on: `app`, winit or the UI thread; the page goes back to the caller's thread.
//!
//! - It goes over a file's lines as a search does, once, and ends at the last place.
//! - Several places on one line are one line, at the first of them.
//! - An open file is read from its buffer's text, any other as the rows of the places are: from the
//!   root, or its own directory outside it, following no link, and never one that may hold secrets
//!   by a name or by an open buffer that withholds the same file.
//! - A line that something is said of has its messages; one that is empty, or past the file's end now,
//!   is listed for them too, with no text to edit.
//! - A file larger than [`SCAN_MAX`] is not read, nor one past [`READ_MAX`] bytes in all.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use oso_core::decode::BOM;
use oso_core::editor::{
    ListedMessage, ListedPlaces, PlacesOfFile, ResultLine, ResultSource, ResultsPage,
    ResultsSearch, VisitColumn,
};

use super::Leads;
use super::files::{Search, Searcher};
use super::preview::SCAN_MAX;
use super::preview::lines::{Reached, reach, reached_from};
use super::whole::{RopeReader, Stamp, Whole, page_without, request};
use crate::walk::real_home;

/// The most bytes read of all the files of one list.
const READ_MAX: u64 = 256 << 20;

/// A place in a file: its line, from 1, and the column on it.
pub(super) type PlaceAt = (usize, VisitColumn);

/// What a line is to the places wanted.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Wanted {
    /// One of them is on it, at this byte.
    At(Range<usize>),
    /// None is on it, and some come later.
    No,
    /// None is on it or comes later.
    Over,
}

/// The places wanted of one file that its lines so far did not reach.
pub(super) struct Places(std::iter::Peekable<std::vec::IntoIter<PlaceAt>>);

impl Places {
    /// `places`, in any order.
    pub(super) fn new(mut places: Vec<PlaceAt>) -> Self {
        // Stable: the first place given on a line is the one kept, among equal columns.
        places.sort_by_key(|&(line, column)| (line, units(column)));
        places.dedup_by_key(|&mut (line, _)| line);
        Self(places.into_iter().peekable())
    }

    /// What the line `line`, from 1, which holds `bytes`, is to them. Lines come in order; one that
    /// is empty may be left out.
    pub(super) fn look(&mut self, line: usize, bytes: &[u8]) -> Wanted {
        while self.0.next_if(|&(at, _)| at < line).is_some() {}
        match self.0.next_if(|&(at, _)| at == line) {
            Some((_, column)) => {
                let at = byte_at(line, bytes, column);
                Wanted::At(at..at)
            }
            None if self.0.peek().is_some() => Wanted::No,
            None => Wanted::Over,
        }
    }
}

fn units(column: VisitColumn) -> usize {
    match column {
        VisitColumn::Chars(units) | VisitColumn::Utf8(units) | VisitColumn::Utf16(units) => units,
    }
}

/// The byte of `bytes`, the line `line` from 1, that `column` is at: the start of the character it
/// is in, or the line's end if it is past that. A byte that is no text counts as a character. A
/// byte order mark is before the first column.
fn byte_at(line: usize, bytes: &[u8], column: VisitColumn) -> usize {
    let mark = if line == 1 && bytes.starts_with(BOM) {
        BOM.len()
    } else {
        0
    };
    let mut left = units(column);
    let mut at = mark;
    for chunk in bytes[mark..].utf8_chunks() {
        let valid = chunk.valid().chars().map(|c| {
            let units = match column {
                VisitColumn::Chars(_) => 1,
                VisitColumn::Utf8(_) => c.len_utf8(),
                VisitColumn::Utf16(_) => c.len_utf16(),
            };
            (c.len_utf8(), units)
        });
        for (len, units) in valid.chain(chunk.invalid().iter().map(|_| (1, 1))) {
            if left < units {
                return at;
            }
            left -= units;
            at += len;
        }
    }
    at
}

/// What the lines of one file came to.
enum Taken {
    Lines(Vec<ResultLine>),
    /// The file may hold secrets.
    Withheld,
    Unreadable,
}

/// Reads the files of one list.
struct Reader<'a> {
    search: &'a Search,
    root: &'a Path,
    places: &'a ListedPlaces,
    home: Option<PathBuf>,
    leads: Leads,
    stamp: Stamp,
    /// Where each directory a file was read from leads.
    led: HashMap<&'a Path, Option<Vec<PathBuf>>>,
    /// How many more bytes may be read.
    left: u64,
    searcher: Searcher,
}

impl<'a> Reader<'a> {
    /// The lines of `file`: `None` if a newer search took the place of this one.
    fn take(&mut self, file: &'a PlacesOfFile) -> Option<Taken> {
        let name = Arc::clone(&file.name);
        if let Some(open) = &file.open {
            let mut reader = RopeReader::new(&open.text);
            let from = (name, open.source);
            let reader = (&mut reader as &mut dyn Read, open.text.len() as u64);
            let taken = (self.searcher).run_places(self.search, from, file.at.clone(), reader);
            return Some(told(taken, file, open.source));
        }
        let mut withheld = self.places.withheld.iter();
        if withheld.any(|other| other.path == file.path) {
            return Some(Taken::Withheld);
        }
        let Some((root, path)) = reached_from(&file.path, self.root) else {
            return Some(Taken::Unreadable);
        };
        let leads = (self.led.entry(root)).or_insert_with(|| (self.leads)(root));
        let search = self.search;
        let live = || search.newest();
        let reached = reach((root, leads.as_deref()), path, self.home.as_deref(), &live)?;
        let (opened, identity) = match reached {
            Reached::File(opened, identity) => (opened, identity),
            Reached::Withheld => return Some(Taken::Withheld),
            Reached::Unreadable => return Some(Taken::Unreadable),
        };
        let mut withheld = self.places.withheld.iter();
        if identity.is_some() && withheld.any(|other| other.identity == identity) {
            return Some(Taken::Withheld);
        }
        // Taken as it was opened: a write while it is read makes it another.
        let Ok(metadata) = opened.metadata() else {
            return Some(Taken::Unreadable);
        };
        let most = SCAN_MAX.min(self.left);
        if metadata.len() > most {
            return Some(Taken::Unreadable);
        }
        let source = (self.stamp)(&metadata).map_or(ResultSource::Unknown, ResultSource::File);
        let mut reader = opened.take(most);
        let from = (name, source);
        let whole = (&mut reader as &mut dyn Read, metadata.len());
        let taken = (self.searcher).run_places(search, from, file.at.clone(), whole);
        self.left -= most - reader.limit();
        Some(told(taken, file, source))
    }
}

/// The lines taken of `file`, read from `source`, with what is said of each. If it was read as far
/// as the last place, a line not among them is empty or past its end.
fn told(
    (mut lines, reached): (Vec<ResultLine>, bool),
    file: &PlacesOfFile,
    source: ResultSource,
) -> Taken {
    let mut said: BTreeMap<usize, Vec<ListedMessage>> = BTreeMap::new();
    for (line, message) in &file.said {
        said.entry(*line).or_default().push(message.clone());
    }
    for line in &mut lines {
        if let Some(messages) = said.remove(&line.number()) {
            line.is_said(messages);
        }
    }
    if reached {
        lines.extend(said.into_iter().map(|(number, messages)| {
            let mut line = ResultLine::new(Arc::clone(&file.name), number, b"", 0..0, false);
            line.seal();
            line.read_from(source);
            line.is_said(messages);
            line
        }));
    }
    Taken::Lines(lines)
}

/// The page of the lines at `places`, which `search` lists: `None` if another took its place.
pub(super) fn page_of_places(
    search: &ResultsSearch,
    places: &ListedPlaces,
    home: Option<&Path>,
    (leads, stamp): (Leads, Stamp),
) -> Option<ResultsPage> {
    let running = Search::whole(request(search), Whole::alone(search.hasher.clone(), stamp));
    let mut reader = Reader {
        search: &running,
        root: &search.root,
        places,
        home: real_home(home),
        leads,
        stamp,
        led: HashMap::new(),
        left: READ_MAX,
        searcher: Searcher::default(),
    };
    let (mut lines, mut left_out, mut cut) = (Vec::new(), places.left_out, places.cut);
    for file in &places.files {
        match reader.take(file)? {
            Taken::Lines(taken) => {
                // One past the file's end now, or past a limit.
                let wanted: HashSet<usize> = file.at.iter().map(|(line, _)| *line).collect();
                cut |= taken.len() < wanted.len();
                lines.extend(taken);
            }
            Taken::Withheld => left_out += file.at.len(),
            Taken::Unreadable => cut = true,
        }
    }
    cut |= running.incomplete.load(Ordering::Relaxed);
    (running.newest()).then(|| page_without(search, lines, cut, left_out))
}

#[cfg(test)]
#[path = "placed_tests.rs"]
mod tests;
