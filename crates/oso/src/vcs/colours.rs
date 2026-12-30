//! Syntax colours in a status's hunks (ADR 0127, step 1d), on the status's thread: each side of
//! each hunk a window shows opened as a document no buffer owns, on the syntax threads, as a
//! review's sides are (ADR 0122, step 9), and its runs laid over the hunk's lines.
//!
//! Must not depend on: `app`, `dispatch`, git's runner or the file system; the host's
//! [`Highlighter`] takes the documents, and the host hands their reports back.
//!
//! - A hunk's sides are its own lines: the old side its context and removed lines, the new side
//!   its context and added lines. Nothing more is read: no blob, no file of the work tree.
//! - Only hunks with lines on screen are opened, those that came on screen last first, at most
//!   [`MAX_OPEN`] at once; one that leaves the screen before it is done is closed, and its work
//!   dropped. The syntax threads work on a document in slices of 20 ms, the lines on screen
//!   first, and a side is at most what a status shows of a file, 256 KiB.
//! - A side is opened only in a language with a grammar, and only when every path it names
//!   (its file's, and the one it was renamed from) is judged ordinary by its name (ADR 0044):
//!   a file that may hold secrets has no hunks in a status, and none is parsed here.
//! - A hunk is known by its lines and its sides' languages, so that one read again after a
//!   staging keeps its runs, and one no longer in the text loses them and its documents.
//! - The runs held count toward [`MAX_HELD`]; past it, those of the hunks seen longest ago go.
//! - A side that failed, was lost or refused stays in its diff faces while its hunk is known.
//! - Nothing here logs a file's text, path or highlights.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::buffer::{Mode, Verdict};
use oso_core::review::Side;
use oso_core::rope::Rope;
use oso_core::syntax::Highlights;
use oso_syntax::{Language, MAX_UNOWNED_BYTES, Refused, Report};

use super::layout::lines::{Sides, trim_break};
use super::layout::{Built, File, HunkColours, Section};
use super::patch::Patch;
use crate::git::{os_path, path_verdict};
use crate::review::view::{Highlighter, Projected};

/// The most documents a status keeps open at once, as a review's view (ADR 0122, step 9).
pub(crate) const MAX_OPEN: usize = 8;
/// The most runs and lines a status holds over its hunks.
pub(crate) const MAX_HELD: usize = 1_000_000;
/// The most lines of a window's range looked at, as a review's view.
const MAX_SHOWN_LINES: usize = 1024;

/// What the status's thread is told about colours.
pub(crate) enum Colour {
    /// The host's highlighter while highlighting is on, or none.
    Highlighter(Option<Box<dyn Highlighter>>),
    /// The lines of the text of `generation` that windows show.
    Shown {
        generation: u64,
        lines: Vec<Range<usize>>,
    },
    /// A report of a document it opened.
    Syntax(Report<u64>),
}

/// A hunk's text: its lines' fingerprint and its sides' languages, old then new.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct HunkId {
    print: u64,
    languages: [Option<Language>; 2],
}

/// A side's document while it is open.
struct Open {
    key: u64,
    text: Rope,
    shown: Vec<Range<usize>>,
}

#[derive(Default)]
struct SideState {
    open: Option<Open>,
    projected: Option<Projected>,
    /// It failed, was lost, refused or did not fit: it stays in its diff faces.
    ended: bool,
}

/// A hunk's sides, with a patch it is of, to tell it apart from another of the same print.
struct HunkState {
    patch: Arc<Patch>,
    hunk: usize,
    sides: [SideState; 2],
    /// When it last came on screen.
    seen: u64,
}

impl HunkState {
    fn is(&self, patch: &Arc<Patch>, hunk: usize) -> bool {
        (Arc::ptr_eq(&self.patch, patch) && self.hunk == hunk)
            || match (self.patch.hunks.get(self.hunk), patch.hunks.get(hunk)) {
                (Some(ours), Some(theirs)) => ours.lines == theirs.lines,
                _ => false,
            }
    }

    fn cost(&self) -> usize {
        self.sides
            .iter()
            .map(|side| side.projected.as_ref().map_or(0, cost))
            .sum()
    }
}

fn cost(projected: &Projected) -> usize {
    projected.runs() + projected.lines()
}

/// A hunk on screen: its lines' runs shown on each side, old then new, as line numbers from 1.
struct OnScreen {
    id: HunkId,
    sides: [Option<(u32, u32)>; 2],
}

/// A status's colours: its documents, and the runs of its hunks.
#[derive(Default)]
pub(crate) struct Colours {
    highlighter: Option<Box<dyn Highlighter>>,
    /// The work tree's top, which every path is judged under.
    top: PathBuf,
    next_key: u64,
    hunks: HashMap<HunkId, HunkState>,
    keys: HashMap<u64, (HunkId, Side)>,
    /// Each patch's hunks' fingerprints, by the patch's address, the patch kept alive with them.
    prints: HashMap<usize, (Arc<Patch>, Vec<u64>)>,
    /// The last text laid out, its highlights and its generation.
    built: Option<Arc<Built>>,
    highlights: Option<Highlights>,
    generation: u64,
    /// Where each hunk of the last text is: its section, file and hunk.
    places: HashMap<HunkId, Vec<(Section, usize, usize)>>,
    /// The hunks on screen, the first to open first.
    screen: Vec<OnScreen>,
    /// Counts each look at the screen, which a hunk's `seen` is of.
    clock: u64,
    /// Hunks whose runs changed since the last text or paint.
    changed: HashSet<HunkId>,
    /// What the runs held cost, and the most they may.
    held: usize,
    budget: usize,
}

impl Drop for Colours {
    /// The status went: nothing it opened goes on running or holds a slot.
    fn drop(&mut self) {
        self.close_all();
    }
}

impl Colours {
    /// Takes what the host said, in order: of the reports that waited together, only the
    /// latest of each document counts, each being a whole snapshot.
    pub(crate) fn take_all(&mut self, colours: impl IntoIterator<Item = Colour>, top: &Path) {
        let colours: Vec<Colour> = colours.into_iter().collect();
        let mut latest: HashMap<u64, u64> = HashMap::new();
        for colour in &colours {
            if let Colour::Syntax(report) = colour {
                let stamp = latest.entry(report.buffer).or_insert(report.stamp);
                *stamp = (*stamp).max(report.stamp);
            }
        }
        for colour in colours {
            if let Colour::Syntax(report) = &colour
                && latest.get(&report.buffer) != Some(&report.stamp)
            {
                continue;
            }
            self.take(colour, top);
        }
    }

    /// Takes what the host said.
    fn take(&mut self, colour: Colour, top: &Path) {
        match colour {
            Colour::Highlighter(highlighter) => self.set(highlighter, top),
            Colour::Shown { generation, lines } => self.show(generation, &lines),
            Colour::Syntax(report) => self.report(report),
        }
    }

    /// Takes the host's highlighter, or none to stop: every document closes, and every hunk
    /// goes back to its diff faces.
    pub(crate) fn set(&mut self, highlighter: Option<Box<dyn Highlighter>>, top: &Path) {
        self.reset();
        self.highlighter = highlighter;
        self.top = top.to_path_buf();
    }

    /// Closes every document and forgets every hunk's runs, keeping the highlighter: after the
    /// thread's batch panicked, or when the highlighter changes.
    pub(crate) fn reset(&mut self) {
        self.close_all();
        self.changed.extend(self.hunks.keys().copied());
        self.hunks.clear();
        self.held = 0;
        self.screen.clear();
    }

    fn close_all(&mut self) {
        if let Some(highlighter) = &self.highlighter {
            for key in self.keys.keys() {
                highlighter.close(*key);
            }
        }
        self.keys.clear();
        for state in self.hunks.values_mut() {
            for side in &mut state.sides {
                side.open = None;
            }
        }
    }

    fn close(&mut self, id: HunkId, side: Side) {
        let open = (self.hunks.get_mut(&id)).and_then(|state| state.sides[index(side)].open.take());
        if let Some(open) = open {
            self.keys.remove(&open.key);
            if let Some(highlighter) = &self.highlighter {
                highlighter.close(open.key);
            }
        }
    }

    /// Before a layout: fingerprints the patches of `hunks` not seen yet, and forgets those of
    /// patches gone. O(the bytes of new patches), as reading them was.
    pub(crate) fn patches<'a>(&mut self, patches: impl Iterator<Item = &'a Arc<Patch>>) {
        let mut kept = HashSet::new();
        for patch in patches {
            let at = Arc::as_ptr(patch) as usize;
            kept.insert(at);
            self.prints.entry(at).or_insert_with(|| {
                let prints = patch.hunks.iter().map(|hunk| {
                    let mut hasher = DefaultHasher::new();
                    hunk.lines.hash(&mut hasher);
                    hasher.finish()
                });
                (Arc::clone(patch), prints.collect())
            });
        }
        self.prints.retain(|at, _| kept.contains(at));
    }

    /// The hunk `hunk` of `patch`, `file`'s, by its text.
    fn id(&self, file: &File, patch: &Arc<Patch>, hunk: usize) -> Option<HunkId> {
        let (_, prints) = self.prints.get(&(Arc::as_ptr(patch) as usize))?;
        let language = |path: &[u8]| {
            let path = Path::new(os_path(path).ok()?);
            Language::for_file(Mode::for_path(path), Some(path))
        };
        let old = language(file.from.as_deref().unwrap_or(&file.path));
        Some(HunkId {
            print: *prints.get(hunk)?,
            languages: [old, language(&file.path)],
        })
    }

    /// After a layout: what the text of `generation` is, with its highlights. Hunks no longer
    /// in it lose their runs and documents.
    pub(crate) fn laid(&mut self, built: Arc<Built>, highlights: Highlights, generation: u64) {
        self.places.clear();
        for &(section, file, hunk) in built.hunk_spans.keys() {
            let (Some(shown), Some(patch)) = (
                built.file(section, file),
                built.patches.get(&(section, file)),
            ) else {
                continue;
            };
            let Some(id) = self.id(shown, patch, hunk) else {
                continue;
            };
            if let Some(state) = self
                .hunks
                .get_mut(&id)
                .filter(|state| state.is(patch, hunk))
            {
                // The newest patch, so that the older ones are freed.
                state.patch = Arc::clone(patch);
                state.hunk = hunk;
            }
            self.places
                .entry(id)
                .or_default()
                .push((section, file, hunk));
        }
        let gone: Vec<HunkId> = (self.hunks.keys())
            .filter(|id| !self.places.contains_key(id))
            .copied()
            .collect();
        for id in gone {
            self.forget(id);
        }
        self.screen.retain(|on| self.places.contains_key(&on.id));
        self.built = Some(built);
        self.highlights = Some(highlights);
        self.generation = generation;
        // The text took every run there is.
        self.changed.clear();
    }

    fn forget(&mut self, id: HunkId) {
        self.close(id, Side::Old);
        self.close(id, Side::New);
        if let Some(state) = self.hunks.remove(&id) {
            self.held = self.held.saturating_sub(state.cost());
        }
    }

    /// Closes the documents of hunks off screen, tells those on it what shows, and opens the
    /// sides that want one while fewer than [`MAX_OPEN`] are open, the newest on screen first.
    pub(crate) fn schedule(&mut self) {
        if self.highlighter.is_none() {
            return;
        }
        let on: HashSet<HunkId> = self.screen.iter().map(|on| on.id).collect();
        let off: Vec<(HunkId, Side)> = (self.keys.values())
            .filter(|(id, _)| !on.contains(id))
            .copied()
            .collect();
        for (id, side) in off {
            self.close(id, side);
        }
        let screen = std::mem::take(&mut self.screen);
        for on in &screen {
            for side in [Side::Old, Side::New] {
                self.show_side(on, side);
            }
        }
        'open: for on in &screen {
            for side in [Side::Old, Side::New] {
                if self.keys.len() >= MAX_OPEN || !self.open(on, side) {
                    break 'open;
                }
            }
        }
        self.screen = screen;
    }

    /// Tells `on`'s `side`, if open, what shows of it, when that changed.
    fn show_side(&mut self, on: &OnScreen, side: Side) {
        let Some(open) =
            (self.hunks.get_mut(&on.id)).and_then(|state| state.sides[index(side)].open.as_mut())
        else {
            return;
        };
        let shown = ranges(&open.text, on.sides[index(side)]);
        if shown != open.shown
            && let Some(highlighter) = &self.highlighter
        {
            open.shown.clone_from(&shown);
            highlighter.show(open.key, shown);
        }
    }

    /// Opens a document for `on`'s `side` if it wants one; false if the schedule is full.
    fn open(&mut self, on: &OnScreen, side: Side) -> bool {
        let Some(span) = on.sides[index(side)] else {
            return true;
        };
        let Some(state) = self.hunks.get_mut(&on.id) else {
            return true;
        };
        let wanted = &state.sides[index(side)];
        if wanted.open.is_some()
            || wanted.ended
            || wanted.projected.as_ref().is_some_and(|p| p.done)
        {
            return true;
        }
        let (Some(highlighter), Some(built)) = (&self.highlighter, &self.built) else {
            return true;
        };
        let place = self.places.get(&on.id).and_then(|places| places.first());
        let file = place.and_then(|(section, file, _)| built.file(*section, *file));
        let (Some(file), Some(hunk)) = (file, state.patch.hunks.get(state.hunk)) else {
            return true;
        };
        let state_side = &mut state.sides[index(side)];
        let paths = std::iter::once(&file.path).chain(file.from.as_ref());
        let withheld = paths
            .map(|path| path_verdict(&self.top, path))
            .any(|v| v.is_withheld());
        let text = side_text(&hunk.lines, side);
        let Some(language) = on.id.languages[index(side)] else {
            state_side.ended = true;
            return true;
        };
        if withheld || text.len() > MAX_UNOWNED_BYTES {
            state_side.ended = true;
            return true;
        }
        let text = Rope::from(text.as_str());
        let shown = ranges(&text, Some(span));
        self.next_key += 1;
        let key = self.next_key;
        match highlighter.open(
            key,
            language,
            Verdict::Ordinary,
            text.clone(),
            shown.clone(),
        ) {
            Ok(()) => {
                state_side.open = Some(Open { key, text, shown });
                self.keys.insert(key, (on.id, side));
                true
            }
            Err(Refused::Full) => false,
            Err(Refused::MayHoldSecrets | Refused::TooLarge) => {
                state_side.ended = true;
                true
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
    }

    #[cfg(test)]
    pub(crate) fn open_count(&self) -> usize {
        self.keys.len()
    }
}

impl HunkColours for Colours {
    fn sides(&self, _: Section, file: &File, patch: &Arc<Patch>, hunk: usize) -> Sides<'_> {
        let state = (self.id(file, patch, hunk))
            .and_then(|id| self.hunks.get(&id))
            .filter(|state| state.is(patch, hunk));
        match state {
            Some(state) => [
                state.sides[0].projected.as_ref(),
                state.sides[1].projected.as_ref(),
            ],
            None => [None, None],
        }
    }
}

fn index(side: Side) -> usize {
    match side {
        Side::Old => 0,
        Side::New => 1,
    }
}

/// The text of `lines`' `side`, a hunk's: each line of it without its sign or line break, as
/// the layout writes it, each invalid sequence a U+FFFD, then a line break.
fn side_text(lines: &[Vec<u8>], side: Side) -> String {
    let mut text = String::new();
    for line in lines {
        let ours = match line.first() {
            Some(b' ') => true,
            Some(b'-') => side == Side::Old,
            Some(b'+') => side == Side::New,
            _ => false,
        };
        if ours {
            text.push_str(&String::from_utf8_lossy(&trim_break(line)[1..]));
            text.push('\n');
        }
    }
    text
}

/// The byte ranges of `text` that `span`, a run of its line numbers from 1, covers.
fn ranges(text: &Rope, span: Option<(u32, u32)>) -> Vec<Range<usize>> {
    let Some((first, last)) = span else {
        return Vec::new();
    };
    let row = |number: u32| {
        (number as usize)
            .saturating_sub(1)
            .min(text.max_point().row)
    };
    std::iter::once(text.line_start(row(first))..text.line_end(row(last))).collect()
}

mod runs;
mod screen;

#[cfg(test)]
mod tests;
