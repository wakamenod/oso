//! Highlighting a document's text from its tree, in pieces of whole lines and in bounded
//! slices, the lines a window shows first (ADR 0111).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - A piece is whole lines of at most [`PIECE`] bytes; a longer line is cut at a character,
//!   so a window on a long line waits only for the part it shows. In Markdown, HTML and Org, a
//!   piece widens to the text another grammar parses it meets ([`super::nested`]): inline
//!   text, fences with a language, `<script>` and `<style>` elements, Org's src blocks. An edit
//!   can change such text's highlights past its line.
//! - A query that passes its match limit leaves its piece plain. One stopped by the slice's
//!   end stays to do, unless it had most of a slice: then pieces halve, back up to [`PIECE`]
//!   after a few fit in a row. A piece of [`MIN_PIECE`] bytes, or one widened past the
//!   limit, that still does not fit, or that runs far past its slice, is too slow: its block
//!   of code stays plain ([`super::slow`]), or with none the document fails, as after a slow
//!   parse; and it fails if highlighting takes [`HIGHLIGHT_LIMIT`] in all before it is done. Each counts the worker's time, not the wall clock's (ADR 0172): a
//!   piece the slice stopped that ran less than half a slice of it was held back, and is done
//!   again in the next slice, though pieces still shrink by the wall clock.
//! - A document's queries are compiled at its first call, one after another while what is left
//!   of the slice is as long as the last took, so that a large grammar's share no slice.
//! - Line breaks are never highlighted ([`crate::paint`]).

use std::cell::Cell;
use std::ops::Range;
use std::time::{Duration, Instant};

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::{Defun, Defuns, Highlight, Highlights, Splice};
use tree_sitter::{
    Node, Query, QueryCapture, QueryCursor, QueryCursorOptions, QueryCursorState,
    StreamingIterator, Tree,
};

use super::nested::{Nested, own_ranges, widen};
use super::{Clock, Document, Failure, Parsed, Spent, Stopwatch, defuns, first_screen, until, vue};
use crate::language::Language;
use crate::paint::{Capture, paint_around};
use crate::queries::{Defined, Host, Kind, Queries};

/// The most bytes one piece takes.
pub(super) const PIECE: usize = 16 << 10;

/// The fewest bytes a piece shrinks to.
pub(super) const MIN_PIECE: usize = 1 << 10;

/// How far past its slice's end a piece may run, at least, before the document fails as too
/// slow: tree-sitter asks its progress callback only every so many steps. A slice shorter than
/// this is too short to judge a piece by.
const MIN_OVERRUN: Duration = Duration::from_millis(10);

/// How many pieces in a row must fit before pieces grow again, so that a slow text does not
/// shrink and grow them by turns.
const FITS_TO_GROW: u32 = 4;

/// How much of the worker's time highlighting may take in all until it is done, as a parse has
/// its limits. Past it, the document fails as too slow.
pub(super) const HIGHLIGHT_LIMIT: Duration = Duration::from_secs(2);

/// The longest text a predicate reads: the queries test names (`#match?` on identifiers), and
/// a longer node, which the predicate would copy for each piece, matches none.
const MAX_PREDICATE_BYTES: usize = 1 << 10;

/// The most matches a query keeps in progress at once: past it, its piece stays plain.
const MATCH_LIMIT: u32 = 256;

/// What a call to [`Document::highlight`] came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Highlighted {
    /// The tree is for the newest text, and all of it is highlighted.
    Done,
    /// The slice ran out; call again to go on.
    Paused,
    /// The document stopped for good, and its text is plain.
    Failed(Failure),
}

/// How a piece went.
pub(super) enum Piece {
    /// Its runs, the blocks of code another grammar painted in it, and its defuns, if a query
    /// finds the language's (ADR 0190, step 7).
    Done(
        Vec<(usize, Option<Highlight>)>,
        Vec<Range<usize>>,
        Option<Vec<Defun>>,
    ),
    /// A query passed its match limit: the piece stays plain.
    Limit,
    /// The slice ran out.
    Stopped,
    /// It met code, a fence's, an HTML element's or an Org block's, whose grammar's query was
    /// compiled for it: the piece is done again, and not judged by the time the compiling took
    /// (ADR 0147).
    Compiled,
}

/// Whether a document's queries are ready for a call to highlight.
enum Prepare {
    Ready,
    /// Too little of the slice is left for one still to compile: the next call compiles it.
    Waits,
    /// Its highlights could not be compiled.
    Broken,
}

impl Document {
    /// Parses and highlights for at most about `slice`, going on from where the last call
    /// stopped. Of the text still to highlight, what meets `first` (the ranges windows show)
    /// goes first. Its time limits count the worker's time as `clock` reads it (ADR 0172).
    pub fn highlight(
        &mut self,
        queries: &mut Queries,
        first: &[Range<usize>],
        slice: Duration,
        clock: fn() -> Option<Duration>,
    ) -> Highlighted {
        let budget = slice.min(self.limits.0);
        let deadline = Instant::now() + budget;
        if let Some(failure) = self.failed {
            return Highlighted::Failed(failure);
        }
        match self.prepare(queries, deadline) {
            Prepare::Ready => {}
            Prepare::Waits => return Highlighted::Paused,
            Prepare::Broken => {
                self.fail(Failure::Incompatible);
                return Highlighted::Failed(Failure::Incompatible);
            }
        }
        // What compiling the queries left of the slice; less the first screen's part while
        // there is no tree, which it takes if the parse does not finish (ADR 0278).
        let left = deadline.saturating_duration_since(Instant::now());
        let first_screen = self.first_screen_due(first);
        let parse = if first_screen {
            left.saturating_sub(first_screen::BUDGET)
        } else {
            left
        };
        match self.parse(parse, clock) {
            Parsed::Done => {}
            Parsed::Paused if first_screen => {
                self.paint_first_screen(queries, first, deadline, clock);
                return Highlighted::Paused;
            }
            Parsed::Paused => return Highlighted::Paused,
            Parsed::Failed(failure) => return Highlighted::Failed(failure),
        }
        let watch = Stopwatch::start(clock);
        let done = self.highlight_pieces(queries, first, (budget, deadline), clock);
        self.spent.add(&watch);
        match done {
            Highlighted::Done => {
                self.spent = Spent::default();
                self.end_stages();
            }
            Highlighted::Paused if self.spent.total() > self.limits.2 => {
                self.fail(Failure::TooSlow);
                return Highlighted::Failed(Failure::TooSlow);
            }
            Highlighted::Paused | Highlighted::Failed(_) => {}
        }
        done
    }

    /// Highlights pieces until `deadline`, a slice of `budget` from now, or none is left;
    /// judging each by the worker's time as `clock` reads it.
    fn highlight_pieces(
        &mut self,
        queries: &mut Queries,
        first: &[Range<usize>],
        (budget, deadline): (Duration, Instant),
        clock: Clock,
    ) -> Highlighted {
        // tree-sitter asks its callback only so often, so one piece can run past the deadline.
        // A slice shorter than that is too short to fail a piece by, though pieces shrink in it:
        // only the total limit holds it.
        let judged = budget >= MIN_OVERRUN;
        let overrun = budget.max(MIN_OVERRUN);
        while let Some(piece) = self.next_piece(first) {
            let watch = Stopwatch::start(clock);
            let left = deadline.saturating_duration_since(watch.started());
            if left.is_zero() {
                return Highlighted::Paused;
            }
            let (piece, outcome) = self.highlight_piece(queries, piece, deadline);
            // Compiling is no sign of slow text, and happens once a language: the piece stays
            // to do, and the next goes on from the time now.
            if matches!(outcome, Piece::Compiled) {
                continue;
            }
            // The worker's time, so that a piece the system held back is not judged by the
            // wall clock's (ADR 0172).
            let took = watch.elapsed();
            // A piece that had most of a slice and still did not fit will not fit the next: it
            // shrinks by the wall clock, which costs little and fits pieces to the time the
            // system gives the thread. It fails only if it also ran most of the slice.
            let had_a_slice = left >= budget / 2;
            let ran_a_slice = had_a_slice && took >= budget / 2;
            // A piece widened past the limit, to a block of code, would not shrink with it.
            let shrinks =
                had_a_slice && self.max_piece > MIN_PIECE && piece.len() <= self.max_piece;
            let stuck = matches!(outcome, Piece::Stopped) && ran_a_slice && !shrinks;
            // Too slow for any slice: its block of code stays plain, or the document stops.
            if judged && (stuck || took > left + overrun) {
                if let Some(failed) = self.too_slow(took) {
                    return failed;
                }
                continue;
            }
            match outcome {
                Piece::Done(runs, blocks, defuns) => {
                    self.highlights.replace(piece.clone(), runs);
                    if let Some(found) = defuns {
                        defuns::put(self.language, &mut self.defuns, &piece, found);
                    }
                    self.changes += 1;
                    self.pending.remove(piece.clone());
                    self.repainted(&piece, &blocks);
                    self.slow.painted(&piece);
                    self.fits += 1;
                    if self.fits >= FITS_TO_GROW {
                        self.max_piece = (self.max_piece * 2).min(PIECE);
                        self.fits = 0;
                    }
                }
                Piece::Limit => self.leave_plain(piece),
                Piece::Stopped if shrinks => {
                    self.max_piece /= 2;
                    self.fits = 0;
                }
                Piece::Stopped => return Highlighted::Paused,
                // Gone on from above.
                Piece::Compiled => {}
            }
        }
        Highlighted::Done
    }

    /// The highlights of the newest text: plain where it is not highlighted yet.
    pub fn highlights(&self) -> &Highlights {
        &self.highlights
    }

    /// The defuns of the newest text, as far as it is highlighted: none where it is not yet,
    /// and none at all in a language no query finds them in (ADR 0190, step 7). A Dockerfile's
    /// are as of the last time all of it was highlighted.
    pub fn defuns(&self) -> &Defuns {
        match self.language {
            Language::Dockerfile => &self.stages,
            _ => &self.defuns,
        }
    }

    /// A number that changes whenever the highlights may have, so that a report is sent only
    /// for a change.
    pub(crate) fn changes(&self) -> u64 {
        self.changes
    }

    /// Whether the tree is for the newest text and nothing that meets `ranges` is still to
    /// highlight.
    pub(crate) fn is_highlighted(&self, ranges: &[Range<usize>]) -> bool {
        if !self.current || self.waiting.is_some() || !self.is_read() {
            return false;
        }
        let pending = self.pending.ranges();
        ranges.iter().all(|range| {
            let at = pending.partition_point(|pending| pending.end <= range.start);
            pending
                .get(at)
                .is_none_or(|pending| pending.start >= range.end.max(range.start + 1))
        })
    }

    /// Compiles the queries the document's language needs before any piece, and says whether
    /// they compiled.
    fn prepare(&self, queries: &mut Queries, deadline: Instant) -> Prepare {
        // Org, a diff and SQL have no query, and a component's parts have theirs compiled when met.
        if self.language.grammar().is_none() {
            return Prepare::Ready;
        }
        let mut kinds = vec![Kind::Highlights(self.language)];
        // The queries of a host's code wait for code of theirs (`highlight_piece`): a fence's,
        // or an HTML element's. Markdown's inline grammar is part of Markdown's.
        if let Some(host) = Host::of(self.language) {
            kinds.push(Kind::Injections(host));
        }
        if self.language == Language::Markdown {
            kinds.push(Kind::Highlights(Language::MarkdownInline));
        }
        let needed = kinds.len();
        // A definitions query that does not compile leaves defuns to the lines, and the
        // highlights as they are.
        if let Some(defined) = Defined::of(self.language) {
            kinds.push(Kind::Definitions(defined));
        }
        // One after another, at least one a call, the next only while the slice still holds
        // as long as the last took: C++'s two take about 20 and 25 ms (ADR 0192, step 2a).
        let mut last = None;
        for kind in &kinds {
            if !queries.tried(*kind) {
                let now = Instant::now();
                if last.is_some_and(|took| deadline.saturating_duration_since(now) < took) {
                    return Prepare::Waits;
                }
                queries.prepare(*kind);
                last = Some(now.elapsed());
            }
        }
        if kinds[..needed]
            .iter()
            .all(|kind| queries.get(*kind).is_some())
        {
            Prepare::Ready
        } else {
            Prepare::Broken
        }
    }

    fn leave_plain(&mut self, piece: Range<usize>) {
        self.highlights.replace(piece.clone(), []);
        self.defuns.replace(piece.clone(), Vec::new());
        self.changes += 1;
        self.pending.remove(piece.clone());
        self.repainted(&piece, &[]);
    }

    /// The next piece to highlight: of what is to do and meets `first`, the first; or else
    /// the first of the rest; with what else is to do within its reach.
    pub(super) fn next_piece(&self, first: &[Range<usize>]) -> Option<Range<usize>> {
        let pending = self.pending.ranges();
        let shown = first.iter().find_map(|range| {
            let range = lines(&self.text, range.clone(), self.max_piece);
            let at = pending.partition_point(|pending| pending.end <= range.start);
            pending
                .get(at)
                .filter(|pending| pending.start < range.end)
                .map(|pending| pending.start.max(range.start)..pending.end.min(range.end))
        });
        let range = shown.or_else(|| pending.first().cloned())?;
        // The pending ranges within reach of its start join it, so that edits at many cursors
        // cost a piece a reach, not a piece each; what lies between is highlighted again.
        let reach = range.start.saturating_add(self.max_piece);
        let at = pending.partition_point(|pending| pending.end <= range.start);
        let end = pending[at..]
            .iter()
            .take_while(|pending| pending.start < reach)
            .last()
            .map_or(range.end, |last| last.end.max(range.end));
        Some(cut(&self.text, range.start..end, self.max_piece))
    }

    /// Runs the queries over `piece` until `deadline`, and says what range they ran over: `piece`, widened
    /// to whole inline nodes, fences, `<script>`s, `<style>`s and src blocks, one large block at most.
    pub(super) fn highlight_piece(
        &mut self,
        queries: &mut Queries,
        piece: Range<usize>,
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        self.slow.begin();
        if let Some(table) = &self.lines {
            return table.paint(&self.text, piece);
        }
        match self.language {
            Language::Org => return self.highlight_org(queries, piece, deadline),
            Language::Diff => return self.highlight_diff(piece),
            Language::Vue => return self.highlight_vue(queries, piece, deadline),
            Language::Blade => return self.highlight_blade(queries, piece, deadline),
            Language::Literate => return self.highlight_literate(queries, piece, deadline),
            Language::Ocamllex | Language::Menhir => {
                return self.highlight_lexyacc(queries, piece, deadline);
            }
            _ => {}
        }
        // A new handle on the same tree, so that its nodes outlive the borrows of `self`.
        let Some(tree) = self.tree.clone() else {
            return (piece, Piece::Limit);
        };
        let own = self.highlight_piece_in(queries, &tree, piece, deadline);
        self.with_html(queries, own, deadline)
    }

    /// Runs the queries over `piece` of `tree`, as [`Self::highlight_piece`] does over the
    /// document's own tree.
    pub(super) fn highlight_piece_in(
        &mut self,
        queries: &mut Queries,
        tree: &Tree,
        piece: Range<usize>,
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        let found = match Host::of(self.language) {
            Some(host) => {
                let at = (host, piece.clone(), &mut self.slow);
                widen(&self.text, queries, tree, at, deadline)
            }
            None => Ok((piece.clone(), Nested::default())),
        };
        let (piece, nested) = match found {
            Ok((widened, found)) => {
                // A fence's grammar's query, or an embedded element's, is compiled when one of
                // it is first met (ADR 0147, ADR 0157), and the piece is done again. One a call,
                // so that a piece of many languages' code runs past its slice by one compile at
                // most. Code whose query cannot be compiled stays plain (`highlight_nested`).
                if let Some(kind) = vue::untried(&self.text, &found.code, queries) {
                    queries.prepare(kind);
                    return (piece, Piece::Compiled);
                }
                (widened, found)
            }
            Err(outcome) => return (piece, outcome),
        };
        let outcome = self.highlight_range(queries, tree, nested, piece.clone(), deadline);
        (piece, outcome)
    }

    fn highlight_range(
        &mut self,
        queries: &Queries,
        tree: &Tree,
        nested: Nested,
        piece: Range<usize>,
        deadline: Instant,
    ) -> Piece {
        let Some(prepared) = queries.get(Kind::Highlights(self.language)) else {
            return Piece::Limit;
        };
        let mut captures = Vec::new();
        let small = self.first_screen.painting;
        let found = |node: Node, pattern, index: u32| {
            if small && first_screen::dropped(node) {
                return;
            }
            let class = prepared.classes.get(index as usize).copied().flatten();
            if class.is_some() || prepared.plain == Some(index) {
                captures.push(Capture {
                    range: node.byte_range(),
                    layer: 0,
                    pattern,
                    class,
                });
            }
        };
        let outcome = run(
            &prepared.query,
            tree,
            &self.text,
            piece.clone(),
            deadline,
            found,
        );
        if let Some(outcome) = outcome {
            return outcome;
        }
        super::heredoc::uncover(self.language, &nested.code, &mut captures);
        // An injected grammar's captures win over the block grammar's on the same span.
        let inlines = nested
            .inlines
            .iter()
            .map(|&node| (own_ranges(node), Language::MarkdownInline));
        let code = (nested.code, &nested.blocks[..]);
        for (layer, texts) in [(1, (inlines.collect(), &[][..])), (2, code)] {
            let at = (piece.clone(), layer);
            if let Some(outcome) =
                self.highlight_nested(queries, texts, at, deadline, &mut captures)
            {
                return outcome;
            }
        }
        let defuns = match self.find_defuns(self.language, queries, tree, piece.clone(), deadline) {
            Ok(defuns) => defuns,
            Err(outcome) => return outcome,
        };
        let runs = paint_around(&self.text, piece, captures, &nested.kept);
        Piece::Done(runs, nested.blocks, defuns)
    }
}

/// Runs `query` over `piece` of `tree` until `deadline`, giving each capture's node, pattern
/// and capture index to `found`. `None` when it ran to its end, or how the piece went if it did
/// not.
pub(super) fn run<'tree>(
    query: &Query,
    tree: &'tree Tree,
    text: &Rope,
    piece: Range<usize>,
    deadline: Instant,
    mut found: impl FnMut(Node<'tree>, usize, u32),
) -> Option<Piece> {
    run_by_match(query, tree, text, piece, deadline, |pattern, captures| {
        for capture in captures {
            found(capture.node, pattern, capture.index);
        }
    })
}

/// Runs `query` as [`run`] does, giving each match's pattern and captures to `found`.
pub(super) fn run_by_match<'tree>(
    query: &Query,
    tree: &'tree Tree,
    text: &Rope,
    piece: Range<usize>,
    deadline: Instant,
    mut found: impl FnMut(usize, &[QueryCapture<'tree>]),
) -> Option<Piece> {
    let stopped = Cell::new(false);
    let mut progress = until::<QueryCursorState>(deadline, &stopped);
    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(piece);
    cursor.set_match_limit(MATCH_LIMIT);
    // Never panics: a panic here would cross tree-sitter's C. A predicate copies the node's
    // text each time, so a node too long for a name reads as empty, and matches none.
    let source = |node: Node| {
        let range = node.byte_range();
        let range = match range.len() {
            len if len > MAX_PREDICATE_BYTES => range.start..range.start,
            _ => range,
        };
        text.chunks_in_range(range).map(str::as_bytes)
    };
    let options = QueryCursorOptions::new().progress_callback(&mut progress);
    let mut matches = cursor.matches_with_options(query, tree.root_node(), source, options);
    while let Some(found_match) = matches.next() {
        found(found_match.pattern_index, found_match.captures());
    }
    drop(matches);
    if stopped.get() {
        Some(Piece::Stopped)
    } else if cursor.did_exceed_match_limit() {
        Some(Piece::Limit)
    } else {
        None
    }
}

/// The lines a batch of splices left in `after`, ascending, from the byte before each splice's
/// new text: a node the splice cut short at its end, such as a fence's content, now ends there,
/// and a piece widens only to the nodes it overlaps. So at a line's start, the line before is
/// highlighted again too.
pub(super) fn edited<'a>(
    after: &'a Rope,
    splices: &'a [Splice],
    max_piece: usize,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let mut delta = 0isize;
    splices.iter().map(move |splice| {
        let start = splice.start.saturating_add_signed(delta);
        delta += splice.new_len as isize - splice.old_len as isize;
        lines(
            after,
            start.saturating_sub(1)..start + splice.new_len,
            max_piece,
        )
    })
}

/// `range` widened to whole lines, from the start of its first to the start of the line after
/// its last, but by at most `max_piece` bytes each way, at a character.
pub(super) fn lines(text: &Rope, range: Range<usize>, max_piece: usize) -> Range<usize> {
    let len = text.len();
    let (start, end) = (range.start.min(len), range.end.min(len));
    let line_start = text.line_start(text.offset_to_point(start).row);
    let start = if start - line_start <= max_piece {
        line_start
    } else {
        text.clip_offset(start, Bias::Left)
    };
    let row = text.offset_to_point(end).row;
    let next = if row + 1 < text.line_count() {
        text.line_start(row + 1)
    } else {
        len
    };
    let end = if next - end <= max_piece {
        next
    } else {
        text.clip_offset(end, Bias::Right)
    };
    start..end.max(start)
}

/// The first piece of `range`: whole lines of at most `max_piece` bytes, or `max_piece` bytes of a
/// longer line, cut at a character.
pub(super) fn cut(text: &Rope, range: Range<usize>, max_piece: usize) -> Range<usize> {
    if range.end - range.start <= max_piece {
        return range;
    }
    let limit = range.start + max_piece;
    let line_start = text.line_start(text.offset_to_point(limit).row);
    let end = if line_start > range.start {
        line_start
    } else {
        text.clip_offset(limit, Bias::Left)
    };
    // A piece is never empty, or highlighting would not get on.
    range.start..if end > range.start { end } else { range.end }
}
