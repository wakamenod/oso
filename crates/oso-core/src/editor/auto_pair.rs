//! Brackets and quotes typed in pairs, as Emacs's `electric-pair-mode` and smartparens
//! (ADR 0218): an opener typed brings its closer, a closer typed before the one it brought steps
//! over it, `DEL` between an empty pair deletes both, and an opener typed over a region wraps it. In a
//! Blade template `SPC` in an empty echo does its own (ADR 0372), and in OCaml `*` in an empty `()` makes
//! a comment (ADR 0378). In CSV mode a `"` opens only at a field's start (ADR 0384).
//!
//! Must not depend on: `command` or `keymap`; the typing command and `DEL` call this.
//!
//! Each cursor decides for itself, and all of them go in as one edit, so one key is one undo
//! step, joined with the typing around it as a typed character is. Strings and comments are
//! read as expressions read them (`sexp`): from the buffer's highlights, or with none, its
//! mode's lexer over the cursor's line.

mod echo;
mod quotes;

use std::ops::Range;

use quotes::{Quotes, quotes};

use super::Editor;
use crate::buffer::{BufferId, EditError, Mode, Replacement};
use crate::csv::Place;
use crate::motion::{self, WalkBudget};
use crate::rope::Rope;
use crate::selection::{MarkActive, OffsetEdit, SelectionSet};
use crate::sexp::{self, Literal, Parts, Syntax, Table};

/// The most closers kept to step over. Past it, an opener still brings its closer, but a closer
/// typed before it goes in.
const MAX_BROUGHT_CLOSERS: usize = 4096;

/// What `*` typed between `(` and `)` puts there in OCaml, the cursor in its middle.
const COMMENT: &str = "*  *";

/// The closer an opener brings in a buffer that pairs `quotes`, if it is one.
fn closer_of(opener: char, quotes: Quotes) -> Option<char> {
    match opener {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        quote if quotes.pairs(quote) => Some(quote),
        _ => None,
    }
}

/// Whether `c` closes a pair in a buffer that pairs `quotes`: a quote both opens and closes.
fn is_closer(c: char, quotes: Quotes) -> bool {
    matches!(c, ')' | ']' | '}') || quotes.pairs(c)
}

/// A word's character, as the inhibitions read it: a letter or a digit of any script, or `_`.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The character before `offset`, which is at a character's start.
fn char_before(rope: &Rope, offset: usize) -> Option<char> {
    let mut bytes = [0u8; 4];
    let start = offset.saturating_sub(4);
    let mut len = 0;
    for piece in rope.chunks_in_range(start..offset) {
        // The range may start further back, at a character's start: the last four bytes stay.
        for &b in piece.as_bytes() {
            if len == bytes.len() {
                bytes.copy_within(1.., 0);
                len -= 1;
            }
            bytes[len] = b;
            len += 1;
        }
    }
    // The first bytes may be the end of a character before.
    (0..len)
        .find_map(|from| std::str::from_utf8(&bytes[from..len]).ok())
        .and_then(|text| text.chars().next_back())
}

/// The character at `offset`, which is at a character's start.
fn char_after(rope: &Rope, offset: usize) -> Option<char> {
    rope.chunks_in_range(offset..offset.saturating_add(4))
        .find(|piece| !piece.is_empty())
        .and_then(|piece| piece.chars().next())
}

/// Whether an opener `typed` between `before` and `after` brings its closer. Not before a
/// word's character, as `electric-pair-mode`'s default, nor after a `\`, which escapes it. A
/// quote also not after or before the same quote (the third of `"""` or a fence's
/// ```` ``` ````, or the end of a string it typed none of), nor
/// inside a string, where it is the string's end or a character of it; `'` and `` ` `` not
/// after a word's character, where `'` is an apostrophe, and `'` not in a comment, which is
/// prose. `literal` says what holds the cursor; it is asked only for a quote.
fn pairs_here(
    typed: char,
    before: Option<char>,
    after: Option<char>,
    literal: impl FnOnce() -> Option<Literal>,
) -> bool {
    if after.is_some_and(is_word) || before == Some('\\') {
        return false;
    }
    if matches!(typed, '(' | '[' | '{') {
        return true;
    }
    if before == Some(typed)
        || after == Some(typed)
        || (typed != '"' && before.is_some_and(is_word))
    {
        return false;
    }
    match literal() {
        Some(Literal::Str) => false,
        Some(Literal::Comment) => typed != '\'',
        None => true,
    }
}

/// What a typed character does at one cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Goes in as typed, over the region if one shows.
    Plain,
    /// Goes in with its closer, the cursor between.
    Pair,
    /// Steps over the closer an opener or a snippet brought, a stop's untouched text before it gone.
    Skip,
    /// Wraps the cursor's region in the opener and its closer.
    Wrap,
    /// Makes the comment `(*  *)` of the pair around the cursor, which goes between its blanks.
    Comment,
    /// Opens or closes a Blade echo.
    Echo(echo::Change),
}

/// What one of a typed key's edits inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    /// The character typed: an opener, or a closer at a cursor that does not step over one.
    Typed,
    /// The opener's closer, after a region.
    Close,
    /// The opener and its closer.
    Pair,
    /// The character typed, a space, and what it brings after it.
    Spaced(&'static str),
    /// What `*` puts in an empty pair in OCaml.
    Comment,
    /// Nothing.
    Gone,
}

/// A typed key's edits at every cursor, and what follows from them.
#[derive(Debug, Default)]
struct Plan {
    /// Each edit's range, before the edits, and what it inserts, in the cursors' order.
    edits: Vec<(Range<usize>, Piece)>,
    /// Where each cursor goes, in the offsets after the edits.
    targets: Vec<usize>,
    /// Where each closer brought is, after the edits, ascending.
    closers: Vec<usize>,
    /// Where each closer stepped over is, after the edits, ascending.
    skipped: Vec<usize>,
}

impl Plan {
    /// The edits of `acts` at `selections`, one an act, whose regions show if `region`, for an
    /// opener `open` bytes long and a closer `close` bytes long. Each cursor's place after them
    /// counts what the edits before it inserted and deleted.
    fn of(
        selections: &SelectionSet,
        acts: &[Act],
        region: bool,
        (open, close): (usize, usize),
    ) -> Self {
        let mut plan = Self::default();
        let mut shift = 0isize;
        let at = |offset: usize, shift: isize| offset.saturating_add_signed(shift);
        for (selection, act) in selections.iter().zip(acts) {
            let cursor = selection.cursor;
            let range = if region {
                selection.range()
            } else {
                cursor..cursor
            };
            let (start, end, removed) = (range.start, range.end, range.len().cast_signed());
            match act {
                Act::Plain => {
                    plan.edits.push((range, Piece::Typed));
                    plan.targets.push(at(start, shift) + open);
                    shift += open.cast_signed() - removed;
                }
                Act::Pair => {
                    plan.edits.push((range, Piece::Pair));
                    let between = at(start, shift) + open;
                    plan.targets.push(between);
                    plan.closers.push(between);
                    shift += (open + close).cast_signed() - removed;
                }
                Act::Skip => {
                    if removed > 0 {
                        plan.edits.push((range, Piece::Gone));
                        shift -= removed;
                    }
                    plan.skipped.push(at(cursor, shift));
                    plan.targets.push(at(cursor, shift) + close);
                }
                Act::Wrap => {
                    plan.edits.push((start..start, Piece::Typed));
                    plan.edits.push((end..end, Piece::Close));
                    // The cursor stays at its end of the region: after the closer at the end,
                    // after the opener at the start.
                    plan.targets.push(if cursor == end {
                        at(end, shift) + open + close
                    } else {
                        at(start, shift) + open
                    });
                    shift += (open + close).cast_signed();
                }
                Act::Comment => {
                    plan.edits.push((range, Piece::Comment));
                    plan.targets.push(at(start, shift) + COMMENT.len() / 2);
                    shift += COMMENT.len().cast_signed() - removed;
                }
                Act::Echo(echo::Change::Open(brought)) => {
                    plan.edits.push((range, Piece::Spaced(brought)));
                    let between = at(start, shift) + open;
                    plan.targets.push(between);
                    // The brace after them is one to step over too, whoever wrote it.
                    plan.closers.extend(between..=between + brought.len());
                    shift += (open + brought.len()).cast_signed() - removed;
                }
                Act::Echo(echo::Change::Close(taken)) => {
                    plan.edits.push((cursor..cursor + taken, Piece::Gone));
                    plan.skipped.push(at(cursor, shift));
                    plan.targets.push(at(cursor, shift) + close);
                    shift -= taken.cast_signed();
                }
            }
        }
        plan
    }
}

/// The closers typing brought after their openers, in one buffer, which a typed closer steps
/// over. They follow the buffer's edits, and one goes when an edit takes it, when a closer
/// steps over it, or with all the others when the buffer is undone, read again or another
/// buffer brings one.
#[derive(Debug, Default)]
pub(super) struct BroughtClosers {
    buffer: Option<BufferId>,
    /// Where each closer is, ascending.
    offsets: Vec<usize>,
}

impl BroughtClosers {
    fn has(&self, buffer: BufferId, offset: usize) -> bool {
        self.buffer == Some(buffer) && self.offsets.binary_search(&offset).is_ok()
    }

    /// Forgets the closers at `taken`, ascending, in `buffer`, in one pass.
    fn take(&mut self, buffer: BufferId, taken: &[usize]) {
        if self.buffer != Some(buffer) || taken.is_empty() {
            return;
        }
        let mut next = 0;
        self.offsets.retain(|offset| {
            while taken.get(next).is_some_and(|t| t < offset) {
                next += 1;
            }
            taken.get(next) != Some(offset)
        });
    }

    /// Keeps `added`, ascending, in `buffer`, forgetting another buffer's, in one merge: the
    /// first [`MAX_BROUGHT_CLOSERS`] of them all are kept.
    pub(super) fn add(&mut self, buffer: BufferId, added: &[usize]) {
        if self.buffer != Some(buffer) {
            self.buffer = Some(buffer);
            self.offsets.clear();
        }
        if added.is_empty() {
            return;
        }
        let kept = std::mem::take(&mut self.offsets);
        let mut merged = Vec::with_capacity((kept.len() + added.len()).min(MAX_BROUGHT_CLOSERS));
        let (mut old, mut new) = (kept.iter().peekable(), added.iter().peekable());
        while merged.len() < MAX_BROUGHT_CLOSERS {
            let next = match (old.peek(), new.peek()) {
                (Some(&&a), Some(&&b)) if a <= b => old.next(),
                (_, Some(_)) => new.next(),
                (Some(_), None) => old.next(),
                (None, None) => break,
            };
            if let Some(&offset) = next
                && merged.last() != Some(&offset)
            {
                merged.push(offset);
            }
        }
        self.offsets = merged;
    }

    /// Moves the closers in `buffer` through an edit's `steps`, dropping those it takes.
    pub(super) fn follow(&mut self, buffer: BufferId, steps: &[Vec<OffsetEdit>]) {
        if self.buffer != Some(buffer) {
            return;
        }
        for edits in steps {
            if self.offsets.is_empty() {
                return;
            }
            follow_closers(&mut self.offsets, edits);
        }
    }

    /// Forgets the closers in `buffer`, whose text changed in a way they cannot follow.
    pub(super) fn forget(&mut self, buffer: BufferId) {
        if self.buffer == Some(buffer) {
            self.offsets.clear();
        }
    }
}

/// Moves `offsets`, ascending, each a closer's one byte, through `edits`, sorted, apart and in
/// the offsets before them, in place: a closer an edit replaces or deletes goes, and text
/// inserted at a closer goes before it. O(offsets + edits). `selection::follow_sorted` moves an
/// offset the same way, but keeps what an edit takes.
fn follow_closers(offsets: &mut Vec<usize>, edits: &[OffsetEdit]) {
    let (mut old_end, mut new_end, mut next, mut kept) = (0, 0, 0, 0);
    for index in 0..offsets.len() {
        let offset = offsets[index];
        while let Some(edit) = edits.get(next) {
            if edit.start + edit.old_len > offset {
                break;
            }
            new_end += edit.start - old_end + edit.new_len;
            old_end = edit.start + edit.old_len;
            next += 1;
        }
        if edits.get(next).is_some_and(|edit| edit.start <= offset) {
            continue;
        }
        offsets[kept] = new_end + (offset - old_end);
        kept += 1;
    }
    offsets.truncate(kept);
}

impl Editor {
    /// Whether typed brackets and quotes go in pairs (`electric-pair-mode`, ADR 0218): on by
    /// default.
    pub fn electric_pair(&self) -> bool {
        self.electric_pair
    }

    /// Turns typing brackets and quotes in pairs on or off.
    pub fn set_electric_pair(&mut self, on: bool) {
        self.electric_pair = on;
        if !on {
            // Off, only a snippet's closers are stepped over (ADR 0379).
            self.brought_closers = BroughtClosers::default();
        }
    }

    /// The quotes the selected window's buffer pairs, if typing pairs anything there now: with
    /// `electric-pair-mode` on, and where [`Editor::pairs_there`] says so.
    fn pairing(&self) -> Option<Quotes> {
        self.pairs_there().filter(|_| self.electric_pair)
    }

    /// The quotes the selected window's buffer pairs with `electric-pair-mode` on: with no prompt
    /// open, and a buffer that can change, in a mode that pairs.
    fn pairs_there(&self) -> Option<Quotes> {
        if self.prompt().is_some() {
            return None;
        }
        let (_, buffer) = self.current();
        if buffer.read_only().is_some() {
            return None;
        }
        quotes(buffer.mode())
    }

    /// Types `typed` at every cursor of the selected window as `electric-pair-mode` does (ADR
    /// 0218), if it is a bracket or a quote the buffer pairs and pairing changes what it does at
    /// any cursor: an opener brings its closer, the cursor between, or wraps the cursor's region;
    /// a closer steps over the one an opener brought. In a Blade template a space in an empty echo
    /// brings another (ADR 0372), and in OCaml `*` in an empty `()` makes a comment (ADR 0378). Each cursor decides for itself, and the edits go in as one. Returns `false`, having changed nothing, where typing it is plain
    /// typing at every cursor, for the caller to insert.
    pub fn type_paired(&mut self, typed: char) -> Result<bool, EditError> {
        // A character no mode pairs costs nothing more.
        if !matches!(
            typed,
            '(' | '[' | '{' | ')' | ']' | '}' | '"' | '\'' | '`' | ' ' | '*'
        ) {
            return Ok(false);
        }
        let mode = self.current().1.mode();
        let own = matches!(
            (typed, mode),
            (' ', Mode::Blade) | ('*', Mode::Ocaml | Mode::Ocamllex | Mode::Menhir)
        );
        let Some(quotes) = self.pairs_there() else {
            return Ok(false);
        };
        // With the mode off, a snippet's closer is still stepped over (ADR 0379).
        if !self.electric_pair && !matches!(typed, ')' | ']' | '}') {
            return Ok(false);
        }
        let closer = closer_of(typed, quotes);
        if closer.is_none() && !is_closer(typed, quotes) && !own {
            return Ok(false);
        }
        let acts = self.pair_acts(typed, quotes);
        if acts.iter().all(|act| *act == Act::Plain) {
            return Ok(false);
        }
        let mut open = [0u8; 4];
        let open: &str = typed.encode_utf8(&mut open);
        let mut close = [0u8; 4];
        let close: &str = closer.unwrap_or(typed).encode_utf8(&mut close);
        let mut pair = [0u8; 8];
        pair[..open.len()].copy_from_slice(open.as_bytes());
        pair[open.len()..open.len() + close.len()].copy_from_slice(close.as_bytes());
        let pair = std::str::from_utf8(&pair[..open.len() + close.len()]).unwrap_or(open);
        let window = self.window();
        let id = window.buffer();
        let region = window.selections.mark_active().is_active();
        let plan = Plan::of(&window.selections, &acts, region, (open.len(), close.len()));
        let edits: Vec<Replacement<'_>> = (plan.edits.iter())
            .map(|(range, piece)| Replacement {
                range: range.clone(),
                text: match piece {
                    Piece::Typed => open,
                    Piece::Close => close,
                    Piece::Pair => pair,
                    Piece::Spaced(" ") => "  ",
                    Piece::Spaced(_) => "  !!",
                    Piece::Comment => COMMENT,
                    Piece::Gone => "",
                },
            })
            .collect();
        if !edits.is_empty() {
            self.apply_edits(id, &edits)?;
        }
        self.brought_closers.take(id, &plan.skipped);
        self.put_pair_cursors(&plan.targets);
        if edits.is_empty() {
            // As typing would: a key hides the region, though stepping over changed no text.
            if region {
                (self.current_mut().0.selections).set_mark_active(MarkActive::Inactive);
            }
            self.keep_undo_join(id);
        }
        self.brought_closers.add(id, &plan.closers);
        Ok(true)
    }

    /// Moves the selected window's cursors to `targets`, one a cursor, each to where a cursor can
    /// be: past a mark that joined what went in or was stepped over, as after typing. If the
    /// edit merged cursors, they stay where it left them.
    fn put_pair_cursors(&mut self, targets: &[usize]) {
        let (window, buffer) = self.current_mut();
        if window.selections.len() != targets.len() {
            return;
        }
        let display = buffer.display();
        let len = buffer.text().len();
        let mut targets = targets.iter();
        window.selections.update(|selection| {
            if let Some(&target) = targets.next() {
                selection.move_to(motion::cluster_end(&display, target.min(len)));
            }
            Ok::<(), ()>(())
        });
    }

    /// What `typed` does at each cursor of the selected window, in a buffer that pairs `quotes`.
    fn pair_acts(&self, typed: char, quotes: Quotes) -> Vec<Act> {
        let (window, buffer) = self.current();
        let id = window.buffer();
        let rope = buffer.text();
        let display = buffer.display();
        let syntax = Syntax::new(&display, buffer.highlights(), Table::of(buffer.mode()));
        // A key's share at every cursor, as a word motion's (ADR 0101).
        let mut budget = WalkBudget::for_cursors(window.selections.len());
        let mut parts = Parts::new();
        let region = window.selections.mark_active().is_active();
        let blade = buffer.mode() == Mode::Blade;
        let csv = buffer.mode() == Mode::Csv;
        let mut fields = (0, Place::Start);
        (window.selections.iter())
            .map(|selection| {
                let cursor = selection.cursor;
                let stop = region && self.is_untouched_stop(selection);
                let wraps = region && !selection.range().is_empty() && !stop;
                if blade && !wraps {
                    let brought = |at| self.brought_closers.has(id, at);
                    if let Some(change) = echo::change(typed, rope, cursor, brought) {
                        return Act::Echo(change);
                    }
                }
                if typed == ' ' {
                    return Act::Plain;
                }
                if typed == '*' {
                    let empty = !wraps
                        && char_before(rope, cursor) == Some('(')
                        && char_after(rope, cursor) == Some(')')
                        && sexp::literal_at(&syntax, cursor, &mut budget) != Some(Literal::Str);
                    return if empty { Act::Comment } else { Act::Plain };
                }
                // Where a component's part is too far to find, it pairs as in the template.
                let part = syntax.at_with(cursor, &mut parts).unwrap_or(syntax);
                let quotes = quotes.in_part(buffer.mode(), part.table());
                let closer = closer_of(typed, quotes);
                let closes = is_closer(typed, quotes);
                if wraps {
                    return if closer.is_some() {
                        Act::Wrap
                    } else {
                        Act::Plain
                    };
                }
                // A stop's untouched text goes as what is typed comes (ADR 0379).
                let start = if stop {
                    selection.range().start
                } else {
                    cursor
                };
                let after = char_after(rope, cursor);
                if closes && after == Some(typed) && self.brought_closers.has(id, cursor) {
                    return Act::Skip;
                }
                // In CSV mode its fields say what holds the cursor (ADR 0384).
                let paired = closer.is_some()
                    && pairs_here(typed, char_before(rope, start), after, || {
                        if csv {
                            let opens = buffer.quote_opens_field(start, &mut fields);
                            return (!opens).then_some(Literal::Str);
                        }
                        sexp::literal_at(&part, start, &mut budget)
                    });
                if paired { Act::Pair } else { Act::Plain }
            })
            .collect()
    }

    /// What `DEL` at `offset` in the selected window's buffer deletes of the empty pair around it, if
    /// there is one (ADR 0218): with `electric-pair-mode` on, in a buffer that pairs, between an opener it
    /// pairs and that opener's closer, as `electric-pair-delete-adjacent-pairs` has it, whether
    /// typing brought the closer or not. In a Blade template, also the spaces of an empty echo
    /// (ADR 0372).
    pub fn empty_pair_at(&self, offset: usize) -> Option<Range<usize>> {
        let quotes = self.pairing()?;
        let (window, buffer) = self.current();
        if buffer.mode() == Mode::Blade {
            let brought = |at| self.brought_closers.has(window.buffer(), at);
            if let Some(emptied) = echo::emptied(buffer.text(), offset, brought) {
                return Some(emptied);
            }
        }
        let display = buffer.display();
        let syntax = Syntax::new(&display, buffer.highlights(), Table::of(buffer.mode()));
        let part = syntax.at(offset, &mut WalkBudget::new()).unwrap_or(syntax);
        let quotes = quotes.in_part(buffer.mode(), part.table());
        let rope = buffer.text();
        // Each is one byte.
        char_before(rope, offset)
            .and_then(|opener| closer_of(opener, quotes))
            .filter(|closer| char_after(rope, offset) == Some(*closer))
            .map(|_| offset - 1..offset + 1)
    }
}

#[cfg(test)]
mod csharp_tests;
#[cfg(test)]
mod csv_tests;
#[cfg(test)]
mod echo_tests;
#[cfg(test)]
mod ocaml_tests;
#[cfg(test)]
mod tests;
