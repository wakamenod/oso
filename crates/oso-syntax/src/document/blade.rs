//! Where a Blade template's trees are read and what is painted over them (ADR 0372): one tree for the
//! HTML around the pieces [`oso_core::blade`] finds, one for its blocks of PHP (`parts`), and no main
//! tree. The pieces' own marks are painted here.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - The PHP of an echo, a directive or a component's `:name` is read alone, as a Vue template's code
//!   is (`expressions`): as one text, one would run on into the next.
//! - A component's `:name="…"` stays in the HTML, which needs its quotes, and its PHP is painted over.
//! - The `:name` of an `<x-slot:name>` is kept from HTML's grammar, to which the `</x-slot>` that ends it
//!   would end another tag, and is painted here.
//! - The first [`MOST_TEXTS`] pieces of HTML and blocks of PHP are read; what follows stays plain, not
//!   misread. The marks and the short PHP keep their colours to the end.
//! - The outline is the reader's, so a template too broken for HTML's grammar still has one.

use std::ops::Range;
use std::time::Instant;

use oso_core::blade::{self, Kind as Is};
use oso_core::rope::Rope;
use oso_core::syntax::{Defun, DefunKind, Defuns, Highlight};

use super::expressions::{self, Expression};
use super::highlight::Piece;
use super::parts::{Found, Painted, Trees, between, clip, filled, meeting};
use super::php::MOST_TEXTS;
use super::{Document, Parsed, Spent, Stopwatch};
use crate::language::Language;
use crate::paint::paint;
use crate::pending::Pending;
use crate::queries::{Kind, Queries};

/// What the reader found in a template, as of the newest split.
#[derive(Default)]
pub(super) struct Template {
    /// Not mapped through edits: only for a text that is current.
    pieces: Vec<blade::Piece>,
    /// The `:name` of each slot in the HTML that is read, as `pieces`.
    slots: Vec<Range<usize>>,
    /// Mapped through the edits since, to tell what the next split changes.
    pub(super) outline: Defuns,
}

/// The languages of `text`'s parts, with where each is, and what the reader found.
fn split(text: &Rope) -> (Found, Template) {
    let whole: String = text.chunks().collect();
    let pieces = blade::pieces(&whole);
    let (mut html, mut php) = (Vec::new(), Vec::new());
    let mut from = 0;
    for piece in &pieces {
        match piece.kind {
            Is::Value => continue,
            Is::Php if !is_echo(piece) => php.push(piece.inner.clone()),
            _ => {}
        }
        html.push(from..piece.range.start);
        if piece.kind == Is::Text && is_block(piece) {
            html.push(piece.inner.clone());
        }
        from = piece.range.end;
    }
    html.push(from..whole.len());
    let (html, mut slots) = without_slots(&whole, html, &pieces);
    let mut found = Found::new();
    for (language, mut ranges) in [(Language::Html, html), (Language::PhpOnly, php)] {
        ranges.retain(|range| !range.is_empty());
        ranges.truncate(MOST_TEXTS);
        if !ranges.is_empty() {
            found.push((language, ranges));
        }
    }
    let last = (found.first()).and_then(|(language, html)| {
        let html = (*language == Language::Html).then(|| html.last())?;
        Some(html?.end)
    });
    slots.retain(|slot| Some(slot.start) < last);
    let named = blade::named(&whole, &pieces).into_iter();
    let defuns = named.map(|(range, name)| Defun {
        range,
        name,
        kind: DefunKind::Block,
    });
    let mut outline = Defuns::new();
    outline.replace(0..whole.len(), defuns.collect());
    let template = Template {
        pieces,
        slots,
        outline,
    };
    (found, template)
}

/// `html`, ranges of `text`, without the `:name` of each `<x-slot:name>` and `</x-slot:name>`, and those.
/// One in a component's value, of `pieces`, is PHP's and stays.
fn without_slots(
    text: &str,
    html: Vec<Range<usize>>,
    pieces: &[blade::Piece],
) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    const SLOT: &str = "x-slot:";
    let in_value = |at: usize| {
        let next = pieces.partition_point(|piece| piece.range.end <= at);
        (pieces.get(next)).is_some_and(|piece| piece.kind == Is::Value && piece.range.start <= at)
    };
    let (mut rest, mut slots) = (Vec::with_capacity(html.len()), Vec::new());
    for range in html {
        let mut from = range.start;
        for (at, _) in text[range.clone()].match_indices(SLOT) {
            let at = range.start + at;
            if !text[range.start..at].ends_with(['<', '/']) || in_value(at) {
                continue;
            }
            let name = at + SLOT.len();
            let len = (text[name..range.end].bytes())
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                .count();
            rest.push(from..name - 1);
            slots.push(name - 1..name + len);
            from = name + len;
        }
        rest.push(from..range.end);
    }
    (rest, slots)
}

/// Whether `piece`, PHP, is a `<?= … ?>`, which holds a value and no statements.
fn is_echo(piece: &blade::Piece) -> bool {
    piece.inner.start - piece.range.start == "<?=".len()
}

/// Whether `piece`, a text, is an `@verbatim`, whose marks are Blade's and what it holds is HTML.
fn is_block(piece: &blade::Piece) -> bool {
    piece.inner.start - piece.range.start == "@verbatim".len()
}

impl Template {
    /// What to paint again when this comes in place of `old`, mapped to the same text, whose pieces were
    /// at `before`: every piece that is not where one was, and the start of each such name of the outline.
    fn changes(&self, before: &[Range<usize>], old: &Defuns) -> [Vec<Range<usize>>; 2] {
        let now: Vec<_> = self
            .pieces
            .iter()
            .map(|piece| piece.range.clone())
            .collect();
        let start = |defun: &Defun| defun.range.start..defun.range.start + 1;
        let mut names: Vec<_> = (either(self.outline.iter(), old.iter(), |defun| {
            (defun.range.start, usize::MAX - defun.range.end)
        }))
        .into_iter()
        .map(start)
        .collect();
        names.dedup();
        let pieces = either(before.iter(), now.iter(), |range| (range.start, range.end));
        [pieces.into_iter().cloned().collect(), names]
    }
}

/// What is in one of `a` and `b` and not in the other, each in the order of `key`.
fn either<'a, T: PartialEq, K: Ord>(
    a: impl Iterator<Item = &'a T>,
    b: impl Iterator<Item = &'a T>,
    key: impl Fn(&T) -> K,
) -> Vec<&'a T> {
    let (mut a, mut b) = (a.peekable(), b.peekable());
    let mut found = Vec::new();
    loop {
        match (a.peek(), b.peek()) {
            (Some(x), Some(y)) if x == y => {
                a.next();
                b.next();
            }
            (Some(x), Some(y)) if key(x) <= key(y) => found.extend(a.next()),
            (_, Some(_)) => found.extend(b.next()),
            (Some(_), None) => found.extend(a.next()),
            (None, None) => return found,
        }
    }
}

impl Trees {
    /// Takes `template` as what the reader found in the text at hand; the `first` changes nothing, as all
    /// of the text is still to highlight.
    fn set_template(&mut self, template: Template, first: bool) {
        if !first {
            for ranges in template.changes(self.holes.ranges(), &self.template.outline) {
                self.changed.add(ranges);
            }
        }
        self.holes = Pending::apart();
        self.holes
            .add(template.pieces.iter().map(|piece| piece.range.clone()));
        self.template = template;
    }
}

impl Document {
    /// Splits a template and parses its HTML and its blocks of PHP until `deadline`, timed by `watch`,
    /// started now, and marks what changed as to highlight again. `None` once every tree is current,
    /// as for a parse.
    pub(super) fn read_blade(&mut self, deadline: Instant, watch: Stopwatch) -> Option<Parsed> {
        let first = self.parts.is_none();
        if first {
            self.pending.all(self.highlights.len());
        }
        let trees = self.parts.get_or_insert_with(Trees::new);
        let spent = match self.running.take() {
            Some((_, spent)) => spent,
            None => {
                let (found, template) = split(&self.text);
                trees.set(&self.text, found, Pending::apart());
                trees.set_template(template, first);
                Spent::default()
            }
        };
        self.read_parts(spent, deadline, watch)
    }

    /// Highlights `piece` of a template from the trees it meets, with Blade's marks and the PHP in them,
    /// and finds the names its outline has there.
    pub(super) fn highlight_blade(
        &mut self,
        queries: &mut Queries,
        piece: Range<usize>,
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        let Some(mut trees) = self.parts.take() else {
            return (piece, Piece::Limit);
        };
        let pieces = &trees.template.pieces;
        let first = pieces.partition_point(|found| found.range.end <= piece.start);
        let last = pieces.partition_point(|found| found.range.start < piece.end);
        let meets = pieces.get(first..last).unwrap_or(&[]).to_vec();
        let mut code: Vec<Expression> = (meets.iter())
            .filter_map(|found| expression(&self.text, found))
            .collect();
        // Many of them cost their colours, not the document's.
        if self.spent.total() > self.limits.2 / 2 {
            code.clear();
        }
        let piece = expressions::whole(&piece, code.iter().map(|code| &code.range));
        let kind = Kind::Highlights(Language::PhpOnly);
        if !code.is_empty() && !queries.tried(kind) {
            queries.prepare(kind);
            self.parts = Some(trees);
            return (piece, Piece::Compiled);
        }
        let outcome = match self.paint_parts(queries, &mut trees, &piece, deadline) {
            Ok((painted, _)) => self
                .paint_code(queries, (&piece, painted), code, deadline)
                .map_or_else(
                    |stopped| stopped,
                    |mut painted| {
                        for found in &meets {
                            paint_marks(found, &piece, &mut painted);
                        }
                        let slots = meeting(&trees.template.slots, &piece).iter();
                        painted.extend(slots.map(|slot| {
                            let slot = slot.start.max(piece.start)..slot.end.min(piece.end);
                            (slot, Highlight::Function)
                        }));
                        let meets = |defun: &&Defun| {
                            defun.range.start < piece.end && piece.start < defun.range.end
                        };
                        let names = trees.template.outline.iter().filter(meets).cloned();
                        Piece::Done(filled(&piece, painted), Vec::new(), Some(names.collect()))
                    },
                ),
            Err(outcome) => outcome,
        };
        self.parts = Some(trees);
        (piece, outcome)
    }

    /// `painted`, what the trees say of `piece`, with `code` painted over it, or how the piece went if
    /// that was stopped.
    fn paint_code(
        &mut self,
        queries: &Queries,
        (piece, mut painted): (&Range<usize>, Painted),
        code: Vec<Expression>,
        deadline: Instant,
    ) -> Result<Painted, Piece> {
        let mut captures = Vec::new();
        for code in &code {
            let code = (code, Language::PhpOnly);
            if let Some(stopped) = self.read_expression(queries, code, 0, deadline, &mut captures) {
                return Err(stopped);
            }
        }
        if !captures.is_empty() {
            let code: Vec<_> = code.into_iter().map(|code| code.range).collect();
            // In place of the colours HTML gives a component's value.
            let html = filled(piece, std::mem::take(&mut painted));
            clip(html, piece.start, &between(&code, piece), &mut painted);
            let runs = paint(&self.text, piece.clone(), captures);
            clip(runs, piece.start, &code, &mut painted);
        }
        Ok(painted)
    }
}

/// The PHP of `piece` that is read alone, unless it is too long.
fn expression(text: &Rope, piece: &blade::Piece) -> Option<Expression> {
    let code = piece.code()?;
    let name = match piece.kind {
        // A block is in the tree of them all.
        Is::Php if !is_echo(piece) => return None,
        Is::Directive => &piece.name,
        _ => &(0..0),
    };
    if name.len() > expressions::MOST {
        return None;
    }
    let name: String = text.chunks_in_range(name.clone()).collect();
    expressions::of_php(&name, code)
}

/// Adds what `found` has of Blade's own in `piece`: a comment, a directive's name, and the marks around a
/// block. The braces of an echo are plain, as a Vue template's.
fn paint_marks(found: &blade::Piece, piece: &Range<usize>, painted: &mut Painted) {
    let mut add = |range: Range<usize>, class| {
        let range = range.start.max(piece.start)..range.end.min(piece.end);
        if range.start < range.end {
            painted.push((range, class));
        }
    };
    let (all, inner) = (&found.range, &found.inner);
    let marks = [all.start..inner.start, inner.end..all.end];
    match found.kind {
        Is::Comment => add(all.clone(), Highlight::Comment),
        Is::Directive => add(all.start..found.name.end, Highlight::Keyword),
        Is::Php => marks
            .into_iter()
            .for_each(|mark| add(mark, Highlight::Keyword)),
        Is::Text if is_block(found) => {
            marks
                .into_iter()
                .for_each(|mark| add(mark, Highlight::Keyword));
        }
        Is::Echo | Is::Value | Is::Text => {}
    }
}
