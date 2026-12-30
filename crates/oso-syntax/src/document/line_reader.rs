//! Highlighting and definitions in the languages with no tree-sitter grammar that a reader in
//! `oso_core` reads line by line, as SQL (ADR 0348, ADR 0362, ADR 0363, ADR 0364, ADR 0375): the reader's state is kept at a
//! line's start every few KiB, and each piece's lines read again from the state before them to be
//! painted. [`Reader`] is what a language gives, and [`of`] lists them.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - A pass reads the text in the worker's slices, a stride of [`STRIDE`] bytes at a time, and
//!   keeps one [`Point`] a stride: no table of words, whatever the text.
//! - After an edit it reads on from the last point before it, and stops at a point past it whose
//!   state is the one it had. The lines between are painted again. So a key costs a stride or two,
//!   and opening a comment what it takes in.
//! - The same pass finds the definitions, which the others' queries find ([`super::defuns`]): a
//!   point keeps those it is in, the outermost first, of which a reader follows a few at most.
//! - A nested text, a fence's or an Org block's, is read whole each time it is painted, as its
//!   size has a limit ([`super::nested`]).

mod moved;

use std::fmt::Debug;
use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::{Defun, Highlight, Splice};

use moved::{Moved, map_definitions};

use super::clock::{Spent, Stopwatch};
use super::highlight::{Piece, lines};
use super::{Document, Failure, Parsed, cabal, groovy, objc, sql, xml};
use crate::language::Language;
use crate::paint::{Capture, paint};
use crate::pending::Pending;
use crate::queries::Defined;

/// What a line leaves for the next in one language; a text starts from the default. Its size must
/// not grow with the text, as a copy is kept every few KiB.
pub(super) trait Reader: Clone + Debug + Default + PartialEq + Send + 'static {
    type Definition: Definition;

    /// Reads `line`, one line's text with or without its line break, from this state, which it
    /// leaves as the next line's. Gives the pieces drawn in a face, ascending and apart.
    fn read(&mut self, line: &str, piece: impl FnMut(Range<usize>, Highlight));

    /// Reads `line`, which starts at the offset `start`, as [`Self::read`] does, and follows in
    /// `open` the definitions it is in, the outermost first, and no more than a fixed number. Gives
    /// `defined` each to list that ends in the line.
    fn read_definitions(
        &mut self,
        line: (usize, &str),
        open: &mut Vec<Self::Definition>,
        defined: impl FnMut(Self::Definition),
    );
}

/// A definition as a [`Reader`] follows it, in the text's offsets.
pub(super) trait Definition: Clone + Debug + Send + 'static {
    type Kind: PartialEq;

    /// To its last piece while it is open.
    fn range(&self) -> &Range<usize>;
    fn range_mut(&mut self) -> &mut Range<usize>;
    /// Empty where it has none, or none was read yet.
    fn name(&self) -> &Range<usize>;
    fn name_mut(&mut self) -> &mut Range<usize>;
    /// What it is, as far as it was read, with all that the reader goes on from.
    fn kind(&self) -> Self::Kind;
    /// It, if it is one to list.
    fn listed(self) -> Option<Self>;
    fn defun(&self) -> Defun;
}

/// What a language's reader left along a document's text, whichever language it is.
pub(super) trait Kept: Debug + Send {
    /// Follows a batch of edits, as [`Splice`] says, between two passes.
    fn map(&mut self, splices: &[Splice]);
    /// Reads what was edited, until `deadline`. The lines to paint again once it is done, or none
    /// if the deadline came first.
    fn read(&mut self, text: &Rope, deadline: Instant) -> Option<Vec<Range<usize>>>;
    /// Paints `piece`, and finds the definitions that meet it.
    fn paint(&self, text: &Rope, piece: Range<usize>) -> (Range<usize>, Piece);
    /// Where its points are.
    #[cfg(test)]
    fn points(&self) -> Vec<usize>;
}

/// Adds the captures of a nested text, in the ranges given, which meet a piece, as of a layer.
type Nested = fn(&Rope, &[tree_sitter::Range], (&Range<usize>, u8), &mut Vec<Capture>);

/// A language's reader.
pub(super) struct Lines {
    /// Nothing read yet of a text of so many bytes.
    table: fn(usize) -> Box<dyn Kept>,
    pub(super) nested: Nested,
}

/// The reader of `language`, for one that is read line by line.
pub(super) fn of(language: Language) -> Option<Lines> {
    fn reader<R: Reader>() -> Lines {
        Lines {
            table: |len| Box::new(Table::<R>::new(len)),
            nested: nested::<R>,
        }
    }
    match language {
        Language::Sql => Some(reader::<sql::State>()),
        Language::Xml => Some(reader::<xml::State>()),
        Language::Groovy => Some(reader::<groovy::State>()),
        Language::Cabal => Some(reader::<cabal::State>()),
        Language::ObjectiveC => Some(reader::<objc::State>()),
        _ => None,
    }
}

/// How many bytes, to the end of a line, lie between two points.
pub(super) const STRIDE: usize = 4 << 10;

/// What the reader had at a line's start.
#[derive(Clone, Debug)]
struct Point<R: Reader> {
    at: usize,
    state: R,
    /// The definitions the line is in, as far as they were read, the outermost first.
    open: Vec<R::Definition>,
}

impl<R: Reader> Point<R> {
    fn start() -> Self {
        Self {
            at: 0,
            state: R::default(),
            open: Vec::new(),
        }
    }

    /// Whether reading on from `other`, at the same place, gives the same: of the definition they
    /// are in, what its name is does not count, only whether it was read, as then it lies behind both.
    fn same(&self, other: &Self) -> bool {
        let alike = |a: &R::Definition, b: &R::Definition| {
            a.range() == b.range()
                && a.kind() == b.kind()
                && a.name().is_empty() == b.name().is_empty()
        };
        self.state == other.state
            && self.open.len() == other.open.len()
            && self.open.iter().zip(&other.open).all(|(a, b)| alike(a, b))
    }
}

/// A pass from a point before an edit, which a slice may stop part way.
#[derive(Debug)]
struct Pass<R: Reader> {
    /// Where its first edited line starts.
    from: usize,
    /// Where it reads on.
    next: Point<R>,
    /// The end of the edits it has met: it stops at no point before it.
    until: usize,
    points: Vec<Point<R>>,
    definitions: Vec<R::Definition>,
}

/// What the reader left along a document's text.
#[derive(Debug)]
struct Table<R: Reader> {
    /// Ascending, the first at 0.
    points: Vec<Point<R>>,
    /// The definitions by where they start: those in another come after it.
    definitions: Vec<R::Definition>,
    /// The ranges edited since the last pass, ascending; what was deleted leaves an empty one.
    edited: Vec<Range<usize>>,
    /// The lines the passes since then read again.
    changed: Vec<Range<usize>>,
    pass: Option<Pass<R>>,
}

impl<R: Reader> Table<R> {
    /// Nothing read yet of a text of `len` bytes.
    fn new(len: usize) -> Self {
        Self {
            points: vec![Point::start()],
            definitions: Vec::new(),
            edited: std::iter::once(0..len).collect(),
            changed: Vec::new(),
            pass: None,
        }
    }

    /// A pass over the first of the edits.
    fn start(&self, text: &Rope) -> Pass<R> {
        let first = self.edited.first().map_or(0, |range| range.start);
        let from = text.line_start(text.offset_to_point(first).row);
        // The first point is at 0, whatever the edits.
        let at = self.points.partition_point(|point| point.at <= from);
        let next = match at.checked_sub(1) {
            Some(at) => self.points[at].clone(),
            None => Point::start(),
        };
        Pass {
            from,
            until: from,
            next,
            points: Vec::new(),
            definitions: Vec::new(),
        }
    }

    /// Takes in the edits that start before where `pass` reads on.
    fn meet(&mut self, pass: &mut Pass<R>) {
        let at = pass.next.at.max(pass.from);
        let met = self.edited.partition_point(|range| range.start <= at);
        for range in self.edited.drain(..met) {
            pass.until = pass.until.max(range.end);
        }
    }

    /// Whether what was read before still holds from where `pass` reads on.
    fn stands(&self, pass: &Pass<R>) -> bool {
        let next = &pass.next;
        // A point where a deletion starts has the state from before what went, so the pass reads
        // on past it.
        next.at > pass.from
            && next.at > pass.until
            && self
                .points
                .binary_search_by_key(&next.at, |point| point.at)
                .is_ok_and(|at| self.points[at].same(next))
    }

    /// Reads whole lines of `text`, a stride of them or up to a point of the last pass.
    fn stride(&self, text: &Rope, pass: &mut Pass<R>, buffer: &mut String) {
        let start = pass.next.at;
        // Points that edits left close together thin out again.
        if pass
            .points
            .last()
            .is_none_or(|last| start - last.at >= STRIDE / 2)
        {
            pass.points.push(pass.next.clone());
        }
        let point = &mut pass.next;
        let line = text.offset_to_point(start).row;
        let far = text.clip_offset((start + STRIDE).min(text.len()), Bias::Left);
        // Whole lines of a stride, or one line longer than that.
        let row = text.offset_to_point(far).row.max(line + 1);
        let mut end = if far == text.len() || row >= text.line_count() {
            text.len()
        } else {
            text.line_start(row)
        };
        let after = self.points.partition_point(|old| old.at <= start);
        if let Some(old) = self.points.get(after) {
            end = end.min(old.at);
        }
        buffer.clear();
        buffer.extend(text.chunks_in_range(start..end));
        for line in buffer.split_inclusive('\n') {
            let definitions = &mut pass.definitions;
            point
                .state
                .read_definitions((point.at, line), &mut point.open, |ended| {
                    definitions.push(ended);
                });
            point.at += line.len();
        }
    }

    /// How many definitions start before `offset`.
    fn starts_before(&self, offset: usize) -> usize {
        self.definitions
            .partition_point(|one| one.range().start < offset)
    }

    /// Where the definition that starts at `offset` is, or would be.
    fn starting_at(&self, offset: usize) -> Result<usize, usize> {
        self.definitions
            .binary_search_by_key(&offset, |one| one.range().start)
    }

    /// Puts what `pass` read in place of what was there, and gives the lines it changed.
    fn finish(&mut self, text: &Rope, mut pass: Pass<R>) -> Range<usize> {
        let end = pass.next.at;
        let begun = pass.points.first().unwrap_or(&pass.next);
        let first = begun.at;
        // The ones its first point was in, which it read on in.
        let outer: Vec<usize> = begun.open.iter().map(|open| open.range().start).collect();
        let mut open = std::mem::take(&mut pass.next.open);
        let to_end = end >= text.len();
        if to_end {
            let ended = open.drain(..).filter_map(Definition::listed);
            pass.definitions.extend(ended);
        }
        // Those it stopped in end where they did, but their names may have changed; one not read
        // yet is past where it stopped.
        for open in &open {
            if let Ok(at) = self.starting_at(open.range().start) {
                let mut was = self.definitions[at].clone();
                name_from(&mut was, open, end);
                pass.definitions.push(was);
            }
        }
        pass.definitions.sort_by_key(|one| one.range().start);

        let start = self.starts_before(first);
        let stop = if to_end {
            self.definitions.len()
        } else {
            self.starts_before(end)
        };
        // Where one that starts before the edits ends may have changed. Where it ended and where it
        // ends are to paint too then, by which what is known of it is put right.
        let was = (outer.iter())
            .filter_map(|&start| Some(&self.definitions[self.starting_at(start).ok()?]))
            .chain(&self.definitions[start..stop]);
        let edited = |one: &&R::Definition| one.range().start < pass.from;
        let was: Vec<_> = was.take_while(edited).map(Definition::range).collect();
        let is = pass.definitions.iter().take_while(edited);
        let is: Vec<_> = is.map(Definition::range).collect();
        let changed = first_changed(&was, &is, pass.from);
        let changed = changed.min(end);
        let inner = pass
            .definitions
            .partition_point(|one| one.range().start < first);
        let inner = pass.definitions.split_off(inner);
        self.definitions.splice(start..stop, inner);
        for start in outer {
            if let Ok(at) = self.starting_at(start) {
                self.definitions.remove(at);
            }
        }
        for one in pass.definitions {
            let at = self.starts_before(one.range().start);
            self.definitions.insert(at, one);
        }

        let start = self.points.partition_point(|point| point.at < first);
        let stop = if to_end {
            self.points.len()
        } else {
            self.points.partition_point(|point| point.at < end)
        };
        let after = start + pass.points.len();
        self.points.splice(start..stop, pass.points);
        rename(&mut self.points[after..], open, end);
        if self.points.is_empty() {
            self.points.push(Point::start());
        }
        lines(text, changed..end, usize::MAX)
    }
}

/// Gives `was`, a definition read before, the name that a pass which stopped at `end` read for it
/// in `open`: up to there only, as the lines past it may go on with the name, or name it anew.
fn name_from<D: Definition>(was: &mut D, open: &D, end: usize) {
    let (name, read) = (was.name_mut(), open.name());
    if read.is_empty() || name.start >= end {
        return;
    }
    name.start = read.start;
    if name.end <= end {
        name.end = read.end;
    }
}

/// Gives the points past a pass, which stopped at `end`, the names it read for the definitions in
/// `open`, as far as the same ones are open.
fn rename<R: Reader>(points: &mut [Point<R>], mut open: Vec<R::Definition>, end: usize) {
    open.retain(|open| !open.name().is_empty());
    for point in points {
        let mut any = false;
        for theirs in &mut point.open {
            let start = theirs.range().start;
            if let Ok(at) = open.binary_search_by_key(&start, |open| open.range().start) {
                name_from(theirs, &open[at], end);
                any = true;
            }
        }
        if !any {
            break;
        }
    }
}

/// The first offset to paint: `from`, or where a definition that starts before it ends, if that is
/// earlier and is not the same in `was` and `is`, the ranges before and after, by where they start.
fn first_changed(was: &[&Range<usize>], is: &[&Range<usize>], from: usize) -> usize {
    let not_in = |others: &[&Range<usize>], range: &Range<usize>| {
        let at = others.binary_search_by_key(&range.start, |other| other.start);
        !at.is_ok_and(|at| others[at] == range)
    };
    let gone = was.iter().filter(|range| not_in(is, range));
    let new = is.iter().filter(|range| not_in(was, range));
    gone.chain(new)
        .map(|range| range.end.saturating_sub(1))
        .fold(from, usize::min)
}

impl<R: Reader> Kept for Table<R> {
    fn map(&mut self, splices: &[Splice]) {
        // An edit moves none of what a pass has read, as it waits for the pass's end.
        self.pass = None;
        let mut moved = Moved::new(splices);
        self.points.retain_mut(|point| {
            let Some(at) = moved.line_start(point.at) else {
                return false;
            };
            point.at = at;
            true
        });
        // Those of the definitions the edits touched are read again.
        let open = self.points.iter_mut().flat_map(|point| &mut point.open);
        map_definitions(open, splices);
        map_definitions(self.definitions.iter_mut(), splices);
        let (mut starts, mut ends) = (Moved::new(splices), Moved::new(splices));
        for range in &mut self.edited {
            range.start = starts.before(range.start);
            range.end = ends.after(range.end).max(range.start);
        }
        let mut delta = 0isize;
        self.edited.extend(splices.iter().map(|splice| {
            let start = splice.start.saturating_add_signed(delta);
            delta += splice.new_len as isize - splice.old_len as isize;
            start..start + splice.new_len
        }));
        self.edited.sort_by_key(|range| range.start);
    }

    fn read(&mut self, text: &Rope, deadline: Instant) -> Option<Vec<Range<usize>>> {
        let mut buffer = String::new();
        loop {
            let mut pass = match self.pass.take() {
                Some(pass) => pass,
                None if self.edited.is_empty() => {
                    // One pass may reach back past what the pass before it read.
                    self.changed.sort_by_key(|range| range.start);
                    return Some(std::mem::take(&mut self.changed));
                }
                None => self.start(text),
            };
            loop {
                self.meet(&mut pass);
                if pass.next.at >= text.len() || self.stands(&pass) {
                    break;
                }
                if Instant::now() >= deadline {
                    self.pass = Some(pass);
                    return None;
                }
                self.stride(text, &mut pass, &mut buffer);
            }
            let changed = self.finish(text, pass);
            self.changed.push(changed);
        }
    }

    fn paint(&self, text: &Rope, piece: Range<usize>) -> (Range<usize>, Piece) {
        let at = self.points.partition_point(|point| point.at <= piece.start);
        let mut point = match at.checked_sub(1) {
            Some(at) => self.points[at].clone(),
            None => Point::start(),
        };
        let (from, open) = (point.at, std::mem::take(&mut point.open));
        let mut captures = Vec::new();
        let whole = lines(text, piece.clone(), usize::MAX);
        let read: String = text.chunks_in_range(point.at..whole.end).collect();
        for line in read.split_inclusive('\n') {
            let start = point.at;
            point.state.read(line, |range, class| {
                let range = range.start + start..range.end + start;
                capture(range, class, (&piece, 0), &mut captures);
            });
            point.at += line.len();
        }
        // Those that start between the point and the piece, or hold the point.
        let after = self.starts_before(from);
        let holding = open.iter().filter_map(|open| {
            let at = self.starting_at(open.range().start).ok()?;
            (at < after).then(|| &self.definitions[at])
        });
        let defuns = holding
            .chain(&self.definitions[after..])
            .take_while(|definition| definition.range().start < piece.end)
            .filter(|definition| definition.range().end > piece.start)
            .map(Definition::defun)
            .collect();
        let runs = paint(text, piece.clone(), captures);
        (piece, Piece::Done(runs, Vec::new(), Some(defuns)))
    }

    #[cfg(test)]
    fn points(&self) -> Vec<usize> {
        self.points.iter().map(|point| point.at).collect()
    }
}

/// Adds the capture of `range`, a piece of `class`, if it meets `piece`.
fn capture(
    range: Range<usize>,
    class: Highlight,
    (piece, layer): (&Range<usize>, u8),
    captures: &mut Vec<Capture>,
) {
    if range.end > piece.start && range.start < piece.end {
        captures.push(Capture {
            range,
            layer,
            pattern: 0,
            class: Some(class),
        });
    }
}

/// Adds the captures of a nested text in the language `R` reads, in `ranges`, which meet `piece`, as of `layer`. It
/// starts from nothing, and goes on from one range to the next.
fn nested<R: Reader>(
    text: &Rope,
    ranges: &[tree_sitter::Range],
    at: (&Range<usize>, u8),
    captures: &mut Vec<Capture>,
) {
    let mut state = R::default();
    for range in ranges {
        let read: String = text
            .chunks_in_range(range.start_byte..range.end_byte)
            .collect();
        let mut start = range.start_byte;
        for line in read.split_inclusive('\n') {
            state.read(line, |range, class| {
                capture(range.start + start..range.end + start, class, at, captures);
            });
            start += line.len();
        }
    }
}

impl Document {
    /// Reads the text line by line until `deadline`, timed by `watch`, started now, and marks the lines it read
    /// again as to highlight; it fails once it has passed its limit. `None` once the table is
    /// current, as for a parse.
    pub(super) fn read_lines(&mut self, deadline: Instant, watch: &Stopwatch) -> Option<Parsed> {
        let limit = match self.lines {
            None => self.limits.0,
            Some(_) => self.limits.1,
        };
        let (limit, mut spent) = self.running.unwrap_or((limit, Spent::default()));
        let len = self.text.len();
        if self.lines.is_none() {
            self.lines = of(self.language).map(|reader| (reader.table)(len));
        }
        let read = match &mut self.lines {
            Some(table) => table.read(&self.text, deadline),
            None => Some(Vec::new()),
        };
        spent.add(watch);
        let Some(changed) = read else {
            if spent.total() >= limit {
                return Some(self.fail(Failure::TooSlow));
            }
            self.running = Some((limit, spent));
            return Some(Parsed::Paused);
        };
        match &self.waiting {
            // Edits that cannot be mapped: the next pass starts from nothing.
            Some((None, _)) => {}
            Some((Some(batch), _)) => {
                let mut moved = Pending::default();
                moved.add(changed);
                moved.map(batch);
                self.pending.add(moved.ranges().iter().cloned());
            }
            None => self.pending.add(changed),
        }
        self.current = true;
        self.running = None;
        None
    }

    /// Whether the document has what its pieces are painted from: a tree, or for a language with
    /// no grammar what its own reader keeps.
    pub(super) fn is_read(&self) -> bool {
        self.tree.is_some()
            || self.org.is_some()
            || self.diff.is_some()
            || self.lines.is_some()
            || self.parts.is_some()
    }

    /// Whether the defuns of its language are found with its highlights: by a query, a walk or a line reader's pass.
    pub(crate) fn finds_defuns(&self) -> bool {
        matches!(
            self.language,
            Language::Vue | Language::Blade | Language::Literate
        ) || of(self.language).is_some()
            || Defined::of(self.language).is_some()
            || super::defuns::by_walk(self.language)
    }
}
