//! The look at the places `M-.` was answered with (ADR 0365), on a thread of its own: which are
//! an interface's methods with no body, and which are in a test or a generated file.
//!
//! Must not depend on: the app, the window system or the servers' threads; this works on a
//! snapshot, and what it finds goes back as values.
//!
//! - An open buffer is read from its text then, any other file as a list's rows are: reached
//!   from the server's root or its own directory, following no link.
//! - A file that may hold secrets, by its name or as its buffer was judged, is not read.
//! - At most [`FILES_MAX`] files are read, [`FILE_BYTES`] of each and [`READ_MAX`] of all. A
//!   place in a file not read, or not parsed in time, counts by its path alone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, Mode};
use oso_core::display_map::TabWidth;
use oso_core::rope::Rope;
use oso_lsp::position::{Encoding, Position, to_offset};
use oso_syntax::{Document, Language, Parsed};

use super::super::xrefs::rows::{Home, Withheld};
use super::mocks::{HEAD_BYTES, is_generated, is_test};
use crate::grep::{Leads, reached_from};

/// The most files read for one look.
const FILES_MAX: usize = 64;

/// The largest file read.
const FILE_BYTES: u64 = 2 << 20;

/// The most bytes read of all the files of one look.
const READ_MAX: u64 = 16 << 20;

/// How long one step of a parse runs before the look asks whether it is still wanted.
const SLICE: Duration = Duration::from_millis(20);

/// What a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// An interface's method with no body.
    Declared,
    /// In a test or a generated file.
    Mock,
    /// Anything else.
    Real,
}

/// A place to look at.
pub(super) enum Spot {
    /// In an open buffer, at a byte of its text now; no text if it withholds it.
    Open {
        path: PathBuf,
        text: Option<Rope>,
        offset: usize,
    },
    /// In a file, as the server counts.
    File {
        path: PathBuf,
        at: Position,
        encoding: Encoding,
    },
}

impl Spot {
    fn path(&self) -> &Path {
        match self {
            Self::Open { path, .. } | Self::File { path, .. } => path,
        }
    }
}

/// What a look works on.
pub(super) struct Snapshot {
    /// The server's root, as a URI reads back, which the places' paths are too.
    pub(super) root: PathBuf,
    pub(super) home: Home,
    pub(super) spots: Vec<Spot>,
    pub(super) withheld: Vec<Withheld>,
    /// When the look is worth nothing any more.
    pub(super) until: Instant,
}

/// The language of the file at `path`, if oso knows its interfaces.
pub(super) fn language_of(path: &Path) -> Option<Language> {
    Language::of(Mode::for_path(path)).filter(|language| language.has_interfaces())
}

/// What each of the snapshot's places is, or `None` once `live` says nobody waits.
pub(super) fn look(
    snapshot: &Snapshot,
    leads: Leads,
    live: &dyn Fn() -> bool,
) -> Option<Vec<Found>> {
    let live = || live() && Instant::now() < snapshot.until;
    let mut by_file: HashMap<&Path, Vec<usize>> = HashMap::new();
    let mut files: Vec<&Path> = Vec::new();
    for (index, spot) in snapshot.spots.iter().enumerate() {
        let at = by_file.entry(spot.path()).or_insert_with(|| {
            files.push(spot.path());
            Vec::new()
        });
        at.push(index);
    }
    let mut found = vec![Found::Real; snapshot.spots.len()];
    let mut budget = READ_MAX;
    for (nth, path) in files.into_iter().enumerate() {
        if !live() {
            return None;
        }
        let Some(language) = language_of(path) else {
            continue;
        };
        let indices = &by_file[path];
        let relative = path.strip_prefix(&snapshot.root).unwrap_or(path);
        let test = is_test(relative, language);
        let text = (nth < FILES_MAX)
            .then(|| {
                text_of(
                    snapshot,
                    &snapshot.spots[indices[0]],
                    leads,
                    &mut budget,
                    &live,
                )
            })
            .flatten();
        let Some(text) = text else {
            if test {
                indices.iter().for_each(|&index| found[index] = Found::Mock);
            }
            continue;
        };
        let whole = text.to_string();
        let generated = is_generated(&whole.as_bytes()[..whole.len().min(HEAD_BYTES)], language);
        let parsed = parsed(&whole, language, &text, &live);
        for &index in indices {
            let offset = match &snapshot.spots[index] {
                Spot::Open { offset, .. } => *offset,
                Spot::File { at, encoding, .. } => to_offset(&text, *at, *encoding),
            };
            let document = parsed.as_ref();
            found[index] = if document.is_some_and(|parsed| parsed.declares_only(offset)) {
                Found::Declared
            } else if test
                || generated
                || document.is_some_and(|parsed| parsed.in_test_module(offset))
            {
                Found::Mock
            } else {
                Found::Real
            };
        }
    }
    live().then_some(found)
}

/// The text of the file `spot` is in, if it may be read.
fn text_of(
    snapshot: &Snapshot,
    spot: &Spot,
    leads: Leads,
    budget: &mut u64,
    live: &dyn Fn() -> bool,
) -> Option<Rope> {
    let path = match spot {
        Spot::Open { text, .. } => return text.clone(),
        Spot::File { path, .. } => path,
    };
    let withheld = &snapshot.withheld;
    if Buffer::name_may_hold_secrets(path)
        || (withheld.iter()).any(|held| held.path.as_deref() == Some(path))
    {
        return None;
    }
    let (root, relative) = reached_from(path, &snapshot.root)?;
    let (bytes, identity) = crate::grep::read_whole(
        (root, leads(root).as_deref()),
        relative,
        snapshot.home.real.as_deref(),
        FILE_BYTES.min(*budget),
        live,
    )?;
    *budget -= bytes.len() as u64;
    if identity.is_some() && (withheld.iter()).any(|held| held.identity == identity) {
        return None;
    }
    let decoded = oso_core::load::decode_all(&bytes, TabWidth::default());
    Some(decoded.text().clone())
}

/// `text`, `whole` as a string, parsed; `None` if nothing in it needs the tree, or it could not
/// be parsed while `live`.
fn parsed(
    whole: &str,
    language: Language,
    text: &Rope,
    live: &dyn Fn() -> bool,
) -> Option<Document> {
    let tests = language == Language::Rust && whole.contains("#[cfg(test)]");
    if !tests && !language.may_declare_only(whole) {
        return None;
    }
    let mut document = Document::new(language, text.clone());
    loop {
        match document.parse(SLICE, oso_platform::thread_time::now) {
            Parsed::Done => return Some(document),
            Parsed::Failed(_) => return None,
            Parsed::Paused if live() => {}
            Parsed::Paused => return None,
        }
    }
}

#[cfg(test)]
mod tests;
