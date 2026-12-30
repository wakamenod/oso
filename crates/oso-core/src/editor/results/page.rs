//! The text of a list of a search's results (ADR 0368): the lines found, laid out under their
//! files, and which line of the text shows which.
//!
//! Must not depend on: the editor's state, or the host's threads or I/O. The host builds a page
//! on a thread of its own, as it goes over all of the text.
//!
//! - Any list can use it: a page is made of [`ResultLine`]s, each a file, a line number and the
//!   line's text, whoever found them.
//! - What a row looks like is said in [`Layout`] alone.
//! - A line shows whole up to [`MAX_RESULT_LINE`] bytes, and a longer one around its match, with
//!   `…` where some is left out. A line of a file that may hold secrets has no text.
//! - What a server or a run says of a line stands under it (`page/messages.rs`).
//! - A control character in a path or in what was searched for shows as U+FFFD, so that neither
//!   makes a line of the list.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use super::applying::ResultOutcome;
use super::place::{LineHash, Neighbours};
use crate::buffer::{BufferId, FileStamp};
use crate::display_map::TabWidth;
use crate::load::{Builder, Reloaded};
use crate::project::{LineQuery, cut_bounds, push_cut};
use crate::rope::Rope;
use crate::syntax::{Highlight, Highlights};

mod messages;
mod title;

pub use messages::ListedMessage;
pub use title::ResultsHeading;
pub(in crate::editor) use title::counted;
use title::{printable, title};

/// The most bytes of a line a list shows whole.
pub const MAX_RESULT_LINE: usize = 4 * 1024;

/// The most bytes of lines one list takes. Messages are not counted: each place brings one at most, so
/// they are about 5 MiB more.
pub const MAX_RESULTS_TEXT: usize = 16 * 1024 * 1024;

/// How many bytes before its match a cut line starts.
const BEFORE_MATCH: usize = 1024;

/// What a line of a file that may hold secrets shows for its text (ADR 0114).
const WITHHELD: &str = "may hold secrets";

/// A byte order mark, which no buffer holds.
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// What a search read a file's lines from, so that a change can tell whether it is still the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResultSource {
    /// The file, as it was when it was opened.
    File(FileStamp),
    /// The buffer that has it open with unsaved edits, at this revision.
    Buffer(BufferId, u64),
    #[default]
    Unknown,
}

/// A line a list shows: its file's path from the root, its number from 1, the column of its match
/// in characters, and its text.
#[derive(Clone)]
pub struct ResultLine {
    path: Arc<str>,
    line: usize,
    column: usize,
    /// `None` for a file that may hold secrets.
    text: Option<Box<str>>,
    /// Whether the text is the line as a buffer of the file holds it, so that it may be edited.
    whole: bool,
    source: ResultSource,
    near: Neighbours,
    outcome: Option<ResultOutcome>,
    /// What was typed in it, if it was refused.
    typed: Option<Box<str>>,
    said: Arc<[ListedMessage]>,
}

impl ResultLine {
    /// The line `line` of the file at `path`, whose bytes, with no line break, are `bytes`, and
    /// whose first match is at `first`. With `secret`, the file may hold secrets, and the line
    /// keeps no text.
    pub fn new(
        path: Arc<str>,
        line: usize,
        bytes: &[u8],
        first: Range<usize>,
        secret: bool,
    ) -> Self {
        // As a buffer of the file holds it.
        let mark = if line == 1 && bytes.starts_with(BOM) {
            BOM.len()
        } else {
            0
        };
        let bytes = &bytes[mark..];
        let start = first.start.saturating_sub(mark).min(bytes.len());
        let end = first.end.saturating_sub(mark).clamp(start, bytes.len());
        let column = bytes[..start]
            .utf8_chunks()
            .map(|chunk| chunk.valid().chars().count() + chunk.invalid().len())
            .sum();
        Self {
            path,
            line,
            column,
            whole: false,
            source: ResultSource::Unknown,
            near: Neighbours::default(),
            outcome: None,
            typed: None,
            said: Arc::default(),
            text: (!secret).then(|| shown(bytes, start..end)),
        }
        .judged(bytes)
    }

    /// The same, `whole` only if it shows all of `bytes`, cut nowhere and as they are, and they
    /// hold no `\r`, which a buffer may take for a line's end.
    fn judged(mut self, bytes: &[u8]) -> Self {
        self.whole = (self.text.as_ref())
            .is_some_and(|text| text.as_bytes() == bytes && !bytes.contains(&b'\r'));
        self
    }

    /// Its number in its file, from 1.
    pub fn number(&self) -> usize {
        self.line
    }

    /// `messages` are said of it, each shown once. A line with no text shows none, as they may quote
    /// it.
    pub fn is_said(&mut self, messages: Vec<ListedMessage>) {
        if self.text.is_some() {
            self.said = messages::kept(messages);
        }
    }

    /// It may not be edited, as its file, which is not UTF-8, cannot be saved.
    pub fn seal(&mut self) {
        self.whole = false;
    }

    /// What its file's lines were read from.
    pub fn read_from(&mut self, source: ResultSource) {
        self.source = source;
    }

    /// The lines around it in its file.
    pub fn stands_between(&mut self, near: Neighbours) {
        self.near = near;
    }

    /// The line after it, found later than the rest.
    pub fn followed_by(&mut self, line: LineHash) {
        self.near.after = Some(line);
    }

    /// The lines around it in its file, as [`ResultLine::stands_between`] took them.
    pub fn neighbours(&self) -> Neighbours {
        self.near
    }

    /// It stands on the line `line`, from 1, of what `source` says, between `near`.
    pub(super) fn landed(&mut self, line: usize, source: ResultSource, near: Neighbours) {
        self.line = line;
        self.source = source;
        self.near = near;
    }

    /// An apply came to `outcome`, and `typed` is what was typed: what it reads now, or if it was
    /// refused, what it is to read still.
    pub(super) fn came_to(&mut self, outcome: ResultOutcome, typed: Box<str>) {
        self.outcome = Some(outcome);
        match outcome {
            ResultOutcome::Refused(_) => self.typed = Some(typed),
            ResultOutcome::Changed | ResultOutcome::Done => self.text = Some(typed),
        }
    }

    /// It reads as it does still, as `why` says.
    pub(super) fn stays(&mut self, why: &'static str) {
        self.outcome = Some(ResultOutcome::Refused(why));
    }

    /// It reads `text` now, which may differ from what was found or typed by what a save cleaned.
    pub(super) fn reads(&mut self, text: &str) {
        if self.text.as_deref().is_some_and(|shown| shown != text) {
            self.text = Some(text.into());
        }
    }

    /// How many bytes of [`MAX_RESULTS_TEXT`] it takes.
    pub fn cost(&self) -> usize {
        self.text.as_ref().map_or(0, |text| text.len())
    }
}

/// What a list shows of `line`, whose first match is at `first`.
fn shown(line: &[u8], first: Range<usize>) -> Box<str> {
    let start = if line.len() <= MAX_RESULT_LINE || first.end <= MAX_RESULT_LINE {
        0
    } else {
        first.start.saturating_sub(BEFORE_MATCH)
    };
    let end = (start + MAX_RESULT_LINE).min(line.len());
    let mut text = String::with_capacity(end - start + 2 * '…'.len_utf8());
    push_cut(&mut text, line, cut_bounds(line, start, end));
    text.into()
}

/// Where a line of a list's text leads: its file's path from the root, the line from 1, and the
/// column in characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::editor) struct ResultPlace {
    pub(in crate::editor) path: Arc<str>,
    pub(in crate::editor) line: usize,
    pub(in crate::editor) column: usize,
}

/// A line of the text that shows a line found.
struct Row {
    /// The line of the text, from 0.
    at: usize,
    /// The byte column the found line's own text starts at.
    start: usize,
    /// Whether that text may be edited.
    whole: bool,
    /// Its file may hold secrets, and it shows no text of it.
    withheld: bool,
    /// Its file, by its index.
    file: usize,
    line: usize,
    column: usize,
    near: Neighbours,
    /// What was typed in it when an apply refused it.
    typed: Option<Box<str>>,
    said: Arc<[ListedMessage]>,
    /// How many lines of the text under it say that.
    under: usize,
}

impl Row {
    /// Where its text starts in the list's `text`, edited or not.
    fn starts_in(&self, text: &Rope) -> usize {
        text.line_start(self.at) + self.start
    }
}

/// Which lines of a list's text show what.
#[derive(Default)]
pub(in crate::editor) struct Rows {
    /// Each file's path, and the line of the text it begins on: its heading's.
    files: Vec<(Arc<str>, usize)>,
    /// What each file's lines were read from.
    sources: Vec<ResultSource>,
    /// In the text's order.
    rows: Vec<Row>,
}

impl Rows {
    /// Where the text's line `at` leads: a file's heading to its first line found, and what is said
    /// of a line to that line.
    pub(in crate::editor) fn place(&self, at: usize) -> Option<ResultPlace> {
        let next = self.rows.partition_point(|row| row.at + row.under < at);
        let row = self.rows.get(next)?;
        let (path, heading) = self.files.get(row.file)?;
        (row.at <= at || *heading == at).then(|| ResultPlace {
            path: Arc::clone(path),
            line: row.line,
            column: row.column,
        })
    }

    /// Whether the text's line `at` is a line found, no heading and nothing said of one.
    pub(in crate::editor) fn is_found(&self, at: usize) -> bool {
        self.rows.binary_search_by_key(&at, |row| row.at).is_ok()
    }

    /// Where the text of the first line found starts in the list's `text`.
    pub(in crate::editor) fn first(&self, text: &Rope) -> Option<usize> {
        self.rows.first().map(|row| row.starts_in(text))
    }

    /// Where the text starts, in the list's `text`, of the line found nearest to `place`: in its
    /// file, the first at its line or after it, else the file's last. `None` if the file has none.
    pub(in crate::editor) fn nearest(&self, text: &Rope, place: &ResultPlace) -> Option<usize> {
        let file = (self.files.iter()).position(|(path, _)| *path == place.path)?;
        let of_file = || self.rows.iter().filter(|row| row.file == file);
        of_file()
            .find(|row| row.line >= place.line)
            .or_else(|| of_file().next_back())
            .map(|row| row.starts_in(text))
    }

    /// Where the text starts, in the list's `text`, of the first line found of the file `count`
    /// files after the one the line `at` is in, or before it for a negative count; `None` past
    /// either end.
    pub(in crate::editor) fn file_from(
        &self,
        text: &Rope,
        at: usize,
        count: isize,
    ) -> Option<usize> {
        // The files that begin at `at` or before it.
        let begun = self.files.partition_point(|(_, heading)| *heading <= at);
        let wanted = begun.checked_add_signed(count)?.checked_sub(1)?;
        let row = self.rows.partition_point(|row| row.file < wanted);
        (self.rows.get(row))
            .filter(|row| row.file == wanted)
            .map(|row| row.starts_in(text))
    }

    /// The lines of the list's text whose found line may be edited, each with the column its text
    /// starts at.
    pub(in crate::editor) fn editable(&self) -> impl Iterator<Item = (usize, usize)> {
        (self.rows.iter())
            .filter(|row| row.whole)
            .map(|row| (row.at, row.start))
    }

    /// The found line that the text's line `at` shows, by its index.
    pub(super) fn index_at(&self, at: usize) -> Option<usize> {
        self.rows.binary_search_by_key(&at, |row| row.at).ok()
    }

    /// The path from the root, and what it was read from, of the file `file`.
    pub(super) fn file(&self, file: usize) -> Option<(&Arc<str>, ResultSource)> {
        let (path, _) = self.files.get(file)?;
        Some((path, *self.sources.get(file)?))
    }

    /// The file of the found line `index`.
    pub(super) fn file_of(&self, index: usize) -> usize {
        self.rows[index].file
    }

    /// The found lines of the file `file` whose text the list holds whole, by their indexes.
    pub(super) fn whole_lines_of(&self, file: usize) -> impl Iterator<Item = usize> {
        let first = self.rows.partition_point(|row| row.file < file);
        (self.rows[first..].iter().enumerate())
            .take_while(move |(_, row)| row.file == file)
            .filter(|(_, row)| row.whole)
            .map(move |(at, _)| first + at)
    }

    /// The found line `index`: its number and what stands around it.
    pub(super) fn stands(&self, index: usize) -> (usize, Neighbours) {
        (self.rows[index].line, self.rows[index].near)
    }

    /// The text of the found line `index` in the list's `text`.
    pub(super) fn text_of(&self, text: &Rope, index: usize) -> String {
        let row = &self.rows[index];
        text.chunks_in_range(row.starts_in(text)..text.line_end(row.at))
            .collect()
    }

    /// What was typed in each line refused, and where that line's text is in the list's `text`.
    pub(super) fn typed(&self, text: &Rope) -> Vec<(Range<usize>, &str)> {
        (self.rows.iter())
            .filter_map(|row| {
                let typed = row.typed.as_deref()?;
                Some((row.starts_in(text)..text.line_end(row.at), typed))
            })
            .collect()
    }

    /// The found lines again, as the list's `text` has them.
    pub(super) fn lines(&self, text: &Rope) -> Vec<ResultLine> {
        (self.rows.iter().enumerate())
            .map(|(index, row)| ResultLine {
                path: Arc::clone(&self.files[row.file].0),
                line: row.line,
                column: row.column,
                text: (!row.withheld).then(|| self.text_of(text, index).into()),
                whole: row.whole,
                source: self.sources[row.file],
                near: row.near,
                outcome: None,
                typed: None,
                said: Arc::clone(&row.said),
            })
            .collect()
    }

    /// How many lines and files are listed.
    pub(in crate::editor) fn counts(&self) -> (usize, usize) {
        (self.rows.len(), self.files.len())
    }
}

/// A list's text with its highlights, and which lines show what. `Debug` says nothing of it.
pub struct ResultsPage {
    pub(in crate::editor) text: Reloaded,
    pub(in crate::editor) highlights: Highlights,
    pub(in crate::editor) rows: Rows,
}

impl std::fmt::Debug for ResultsPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultsPage").finish_non_exhaustive()
    }
}

impl ResultsPage {
    /// The page of `lines`, in any order, that `query` found. O(n log n) in the lines and linear
    /// in their text, so a host's thread builds it, never the UI's.
    pub fn new(
        heading: &ResultsHeading<'_>,
        mut lines: Vec<ResultLine>,
        query: &LineQuery,
    ) -> Self {
        // The title counts the files as they follow each other.
        in_order(&mut lines);
        let title = title(heading, &lines);
        Self::titled(&title, lines, &HashMap::new(), query)
    }

    /// The page of `lines` under the first line `title`, with what `notes` say of some files, by
    /// their paths, beside those.
    pub(super) fn titled(
        title: &str,
        mut lines: Vec<ResultLine>,
        notes: &HashMap<Arc<str>, &'static str>,
        query: &LineQuery,
    ) -> Self {
        in_order(&mut lines);
        let layout = Layout::of(&lines);
        let mut out = Writer::default();
        let mut rows = Rows::default();
        let mut found = Vec::new();
        out.push(title, Some(Highlight::GitDetail));
        for mut line in lines {
            if (rows.files.last()).is_none_or(|(path, _)| **path != *line.path) {
                rows.files.push((Arc::clone(&line.path), 0));
                rows.sources.push(line.source);
                let at = layout.begin_file(&mut out, &line.path);
                if let Some(note) = notes.get(&line.path) {
                    out.push(&format!("  {note}"), Some(Highlight::DiffRemoved));
                }
                if let Some(file) = rows.files.last_mut() {
                    file.1 = at;
                }
            }
            layout.begin_row(&mut out, &line);
            rows.rows.push(Row {
                at: out.line,
                start: out.column(),
                whole: line.whole,
                withheld: line.text.is_none(),
                file: rows.files.len() - 1,
                line: line.line,
                column: line.column,
                near: line.near,
                typed: line.typed.take(),
                said: Arc::clone(&line.said),
                under: 0,
            });
            match &line.text {
                Some(text) => {
                    query.highlights(text, &mut found);
                    out.push_marked(text, &found);
                }
                None => out.push(WITHHELD, Some(Highlight::GitDetail)),
            }
            let under = messages::under(&mut out, &line.said, layout.texts());
            if let Some(row) = rows.rows.last_mut() {
                row.under = under;
            }
            if let Some(ResultOutcome::Refused(why)) = line.outcome {
                layout.reason(&mut out, why);
            }
        }
        let mut builder = Builder::new(Some(out.text.len() as u64), TabWidth::default());
        builder.push_text(&out.text);
        builder.finish();
        let mut highlights = Highlights::new(out.text.len());
        highlights.replace(0..out.text.len(), out.runs);
        Self {
            text: builder.snapshot().compared_with(&Rope::new()),
            highlights,
            rows,
        }
    }
}

/// Puts `lines` in the order a list shows them: by path, those outside its root, whose paths are
/// whole, last.
fn in_order(lines: &mut [ResultLine]) {
    lines.sort_by(by_place);
}

fn by_place(a: &ResultLine, b: &ResultLine) -> Ordering {
    let outside = |line: &ResultLine| Path::new(&*line.path).is_absolute();
    (outside(a), &a.path, a.line).cmp(&(outside(b), &b.path, b.line))
}

/// The indexes of `lines` in the order a list shows them.
pub(super) fn order_of(lines: &[ResultLine]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by(|&a, &b| by_place(&lines[a], &lines[b]));
    order
}

/// What a list's rows look like: a file's path on a line of its own, after an empty one, and under
/// it each line found, its number before its text, all texts from one column.
struct Layout {
    /// The cells the numbers take, set to the right.
    number: usize,
}

impl Layout {
    fn of(lines: &[ResultLine]) -> Self {
        let highest = lines.iter().map(|line| line.line).max().unwrap_or(0);
        Self {
            number: highest.to_string().len().max(3),
        }
    }

    /// The column all texts start at.
    fn texts(&self) -> usize {
        self.number + 4
    }

    /// Begins the file at `path`: the text's line it is on.
    fn begin_file(&self, out: &mut Writer, path: &str) -> usize {
        out.push("\n\n", None);
        out.push(&printable(path), Some(Highlight::GitSectionHeading));
        out.line
    }

    /// Begins the row of the line `line`, up to where its text goes.
    fn begin_row(&self, out: &mut Writer, line: &ResultLine) {
        out.push("\n", None);
        let (mark, face) = match line.outcome {
            None => (" ", None),
            Some(ResultOutcome::Refused(_)) => ("!", Some(Highlight::DiffRemoved)),
            Some(ResultOutcome::Changed | ResultOutcome::Done) => {
                ("\u{2713}", Some(Highlight::DiffAdded))
            }
        };
        out.push(mark, face);
        let number = format!(" {:>width$}", line.line, width = self.number);
        out.push(&number, Some(Highlight::GitDetail));
        // With no face, as what is typed at the text's start takes the one before it.
        out.push("  ", None);
    }

    /// Says under a line why it was not changed, from the column the texts start at.
    fn reason(&self, out: &mut Writer, why: &str) {
        out.push("\n", None);
        let said = format!("{:width$}{why}", "", width = self.texts());
        out.push(&said, Some(Highlight::DiffRemoved));
    }
}

/// A text as it is written, with its highlights' runs and the line it is on, from 0.
#[derive(Default)]
struct Writer {
    text: String,
    runs: Vec<(usize, Option<Highlight>)>,
    line: usize,
}

impl Writer {
    fn push(&mut self, text: &str, highlight: Option<Highlight>) {
        self.line += text.bytes().filter(|&byte| byte == b'\n').count();
        self.text.push_str(text);
        self.runs.push((text.len(), highlight));
    }

    /// The byte column it is at.
    fn column(&self) -> usize {
        let line = self.text.rfind('\n').map_or(0, |at| at + 1);
        self.text.len() - line
    }

    /// Pushes a line's text, its ranges `found`, in order, as matches.
    fn push_marked(&mut self, text: &str, found: &[Range<usize>]) {
        let mut at = 0;
        for range in found {
            self.push(&text[at..range.start], None);
            self.push(&text[range.clone()], Some(Highlight::Match));
            at = range.end;
        }
        self.push(&text[at..], None);
    }
}

#[cfg(test)]
mod tests;
