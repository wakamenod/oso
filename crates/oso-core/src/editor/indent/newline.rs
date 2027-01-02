//! `RET` at every cursor of the selected window (ADR 0115): the line break, the spaces and tabs
//! around the cursor that go, the line it leaves reindented when it starts with a closing word
//! (ADR 0215), the new line's indentation by its mode's rules, the line it opens between an
//! opener and its closer, and in Ruby the `end` of a block the line it leaves opens (ADR 0217);
//! and `C-o`'s `open-line`, the breaks with the cursors left before them.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.
//!
//! The text around a cursor is read a little at a time, at most [`SCAN`] bytes, so that a line
//! of a gigabyte of spaces costs no more than a short one.

use std::borrow::Cow;
use std::ops::Range;

use super::justfile::{self, is_justfile};
use super::literate::{self, is_literate};
use super::makefile::{self, keeps_recipe_tabs};
use super::{SCAN, blanks_before, closing_words, endwise, python, reindenting, text_of};
use crate::buffer::{EditError, Mode, Replacement};
use crate::editor::Editor;
use crate::indent::{self, Answer, Budget, Line, MAX_COLUMN, Settings};
use crate::rope::Rope;
use crate::sum_tree::Bias;

/// What `RET` inserts at one cursor, what it replaces, and how far back from the end of
/// what it inserts the cursor goes.
pub(super) struct Planned<'a> {
    pub(super) text: Cow<'a, str>,
    pub(super) range: Range<usize>,
    pub(super) back: usize,
}

/// What `RET` does at one cursor.
pub(super) struct Break {
    /// The spaces and tabs before and after the cursor that go.
    pub(super) range: Range<usize>,
    /// Whether the cursor is between an opener and its closer, with only blanks between.
    pub(super) between: bool,
}

impl Editor {
    /// `RET` at every cursor of the selected window: `count` line breaks `ending`, as one
    /// edit. With `indent`, the spaces and tabs around each cursor go (in Markdown, only those
    /// after it, as two at a line's end break it) and the last new line takes its rules'
    /// indentation; between an opener and its closer (or a start tag and its end tag, ADR 0164),
    /// in the modes that open a line there, the closer goes to a
    /// line of its own and the cursor to an indented line between; in Ruby, after a line that
    /// opens a block with no `end` of its own, an `end` goes on a line after the new one (ADR
    /// 0217); in a Makefile, a recipe line starts with its TAB (ADR 0349), and in a literate file a line of code with its `>` (ADR 0375). A shown region is deleted first. Returns false, changing nothing, if more than `limit` bytes could go in.
    pub fn newline(
        &mut self,
        ending: &str,
        count: usize,
        indent: bool,
        limit: usize,
    ) -> Result<bool, EditError> {
        let id = self.window().buffer();
        if let Some(reason) = self.current().1.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        // What could go in at most, each cursor's indentation at its deepest, twice between
        // brackets, and once more on the line left in a mode with closing words: checked
        // before anything changes, the region too.
        let mode = self.current().1.mode();
        // In CSV mode the blanks around a cursor are a field's, and a tab may part two (ADR 0384).
        let indent = indent && mode != Mode::Csv;
        let left = if closing_words(mode).is_some() {
            MAX_COLUMN
        } else {
            0
        };
        // And in Ruby, the `end` it may add after the new line, on a line of its own (ADR
        // 0217): its indentation is counted in the second new line's above.
        let left = left
            + if mode == Mode::Ruby {
                endwise::END.len()
            } else {
                0
            };
        let set = &self.window().selections;
        // And in a literate file the mark each new line starts with.
        let marked = ending.len()
            + if is_literate(self.current().1) {
                literate::MARK
            } else {
                0
            };
        let deepest = if indent {
            2 * (marked + MAX_COLUMN) + left
        } else {
            0
        };
        let most = marked
            .checked_mul(count)
            .and_then(|breaks| breaks.checked_add(deepest))
            .and_then(|each| each.checked_mul(set.len()));
        if most.is_none_or(|most| most > limit) {
            return Ok(false);
        }
        if set.mark_active().is_active() && set.iter().any(|s| !s.range().is_empty()) {
            let deletes: Vec<_> = set
                .iter()
                .map(|selection| Replacement {
                    range: selection.range(),
                    text: "",
                })
                .collect();
            self.apply_edits(id, &deletes)?;
        }
        // The line left and the new lines are read within one budget, as one command's.
        let mut budget = Budget::new();
        if indent {
            self.reindent_lines_left(&mut budget)?;
        }
        let breaks = ending.repeat(count);
        let planned = self.planned_breaks(&breaks, ending, indent, &mut budget);
        let edits: Vec<_> = planned
            .iter()
            .map(|planned| Replacement {
                range: planned.range.clone(),
                text: &planned.text,
            })
            .collect();
        self.apply_edits(id, &edits)?;
        // Between brackets, the cursor goes back over the closer's new line.
        let backs: Vec<usize> = planned.iter().map(|planned| planned.back).collect();
        let window = &mut self.windows[self.selected];
        if backs.len() == window.selections.len() && backs.iter().any(|&back| back > 0) {
            let mut backs = backs.into_iter();
            window.selections.update(|selection| {
                selection.cursor -= backs.next().unwrap_or(0);
                Ok::<(), ()>(())
            });
        }
        // In Org, a new src code line by its language's rules (ADR 0242).
        if indent {
            self.indent_new_src_lines(&mut budget)?;
        }
        Ok(true)
    }

    /// `C-o` at every cursor of the selected window: `times` line breaks `ending` after each
    /// cursor, as one edit, the cursors staying before them, as Emacs's `open-line`. Nothing is
    /// indented and a shown region is not deleted, but it is no longer shown, as after any
    /// edit. A mark stays where it was in the text, before the breaks inserted where it is.
    /// Returns false, changing nothing, if more than `limit` bytes would go in.
    pub fn open_line(
        &mut self,
        ending: &str,
        times: usize,
        limit: usize,
    ) -> Result<bool, EditError> {
        let id = self.window().buffer();
        if let Some(reason) = self.current().1.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        let set = &self.window().selections;
        let len = ending.len().checked_mul(times);
        let most = len.and_then(|each| each.checked_mul(set.len()));
        let (Some(len), Some(most)) = (len, most) else {
            return Ok(false);
        };
        if most > limit {
            return Ok(false);
        }
        if len == 0 {
            return Ok(true);
        }
        let before: Vec<(usize, Option<usize>)> = set
            .iter()
            .map(|selection| (selection.cursor, selection.mark))
            .collect();
        let mut at: Vec<usize> = before.iter().map(|&(cursor, _)| cursor).collect();
        at.sort_unstable();
        at.dedup();
        let breaks = ending.repeat(times);
        let edits: Vec<_> = at
            .iter()
            .map(|&at| Replacement {
                range: at..at,
                text: &breaks,
            })
            .collect();
        self.apply_edits(id, &edits)?;
        // Where an offset of the text before went, the breaks inserted at it coming after it.
        let moved = |offset: usize| offset + len * at.partition_point(|&cursor| cursor < offset);
        let display = self.current().1.display();
        let window = &mut self.windows[self.selected];
        if window.selections.len() == before.len() {
            let mut before = before.into_iter();
            window.selections.update(|selection| {
                if let Some((cursor, mark)) = before.next() {
                    selection.cursor = crate::motion::cluster_start(&display, moved(cursor));
                    selection.mark =
                        mark.map(|mark| crate::motion::cluster_start(&display, moved(mark)));
                    selection.goal = None;
                }
                Ok::<(), ()>(())
            });
        }
        Ok(true)
    }

    /// Before `RET`'s breaks, in a mode with closing words: reindents each line a cursor leaves
    /// whose text before the cursor starts with one, as Emacs's `electric-indent-mode` does, so
    /// that an `end` typed at a body's indentation goes back to its block (ADR 0215).
    fn reindent_lines_left(&mut self, budget: &mut Budget) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        let Some((rules, closes)) = reindenting(buffer).zip(closing_words(buffer.mode())) else {
            return Ok(());
        };
        let python = buffer.mode() == Mode::Python;
        let rope = buffer.text();
        let tab_width = buffer.tab_width();
        let mut word = [0; CLOSING_WORD];
        let mut rows: Vec<usize> = window
            .selections
            .iter()
            .filter_map(|selection| {
                let at = selection.cursor;
                let row = rope.offset_to_point(at).row;
                let start = rope.line_start(row);
                // Only the indentation before the cursor is read: a cursor in it leaves no word.
                let blanks = rope.clip_offset(at.min(start + SCAN), Bias::Left);
                let from =
                    start + indent::indentation(rope.chunks_in_range(start..blanks), tab_width).0;
                let to = rope.clip_offset((from + CLOSING_WORD).min(at), Bias::Left);
                let left = read_into(rope, from..to.max(from), &mut word);
                closes(left).then_some(row)
            })
            .collect();
        rows.dedup();
        if rows.is_empty() {
            return Ok(());
        }
        if python {
            return self.place_python_clauses(&rows, budget);
        }
        self.reindent_rows(rules, &rows, budget).map(|_| ())
    }

    /// For each cursor, what `RET` inserts and replaces, and how far back from the end of
    /// what it inserts the cursor goes.
    fn planned_breaks<'a>(
        &self,
        breaks: &'a str,
        ending: &str,
        indent: bool,
        budget: &mut Budget,
    ) -> Vec<Planned<'a>> {
        let (window, buffer) = self.current();
        let rope = buffer.text();
        let settings = buffer.indent_settings();
        let mode = buffer.mode();
        let cursors: Vec<usize> = window.selections.iter().map(|s| s.cursor).collect();
        let plain = |at| Planned {
            text: Cow::Borrowed(breaks),
            range: at..at,
            back: 0,
        };
        let rules = mode
            .indent_rules()
            .filter(|_| indent && !buffer.is_internal());
        let Some(rules) = rules else {
            return cursors.iter().map(|&at| plain(at)).collect();
        };
        let mut spots = spots(rope, &cursors, mode);
        if is_literate(buffer) {
            return literate::planned(buffer, (breaks, ending), &cursors, &spots, budget);
        }
        if keeps_recipe_tabs(buffer) {
            return makefile::planned(rope, breaks, &cursors, &spots, budget);
        }
        keep_hard_breaks(rope, settings, &cursors, &mut spots, mode);
        let mut lines = Vec::with_capacity(cursors.len() * 2);
        for (&at, spot) in cursors.iter().zip(&spots) {
            if spot.between {
                lines.push(Line::Empty(at));
            }
            lines.push(Line::New(at));
        }
        let mut answers = rules(rope, settings, &lines, budget).into_iter();
        // Ruby's `end` after a line that opens a block (ADR 0217), read after the new lines'
        // answers so that it never takes their budget.
        let ends = endwise::ends(rope, settings, mode, &cursors, &spots, budget);
        let mut all = Vec::with_capacity(cursors.len());
        for ((&at, spot), end) in cursors.iter().zip(&spots).zip(ends) {
            let middle = if spot.between { answers.next() } else { None };
            // The rules answer every line asked; were one missing, a plain break.
            let planned = match answers.next() {
                Some(last) => {
                    let last = python::pushed_down(rope, settings, mode, spot, last);
                    let planned = planned(breaks, ending, settings, (at, spot), middle, last);
                    match (end, last) {
                        (Some(column), Answer::Column(_)) => {
                            closed(planned, ending, settings, column)
                        }
                        _ => planned,
                    }
                }
                None => plain(at),
            };
            all.push(planned);
        }
        if is_justfile(buffer) {
            justfile::copy_leads(rope, settings, breaks, &cursors, &spots, &mut all, budget);
        }
        all
    }
}

/// The most bytes read at a line's start for the closing word it starts with: longer than
/// the longest, Blade's `@endsectionMissing` cut where it is told, and what may follow it.
const CLOSING_WORD: usize = 16;

/// What `RET` inserts at the cursor `at`, given where it is, the answer for the empty line
/// between brackets if it is between them, and the answer for the last new line.
pub(super) fn planned<'a>(
    breaks: &'a str,
    ending: &str,
    settings: Settings,
    (at, spot): (usize, &Break),
    middle: Option<Answer>,
    last: Answer,
) -> Planned<'a> {
    match (middle, last) {
        (Some(Answer::Column(inner)), Answer::Column(outer)) => {
            let closer = settings.indentation(outer);
            let back = ending.len() + closer.len();
            let text = format!("{breaks}{}{ending}{closer}", settings.indentation(inner));
            Planned {
                text: Cow::Owned(text),
                range: spot.range.clone(),
                back,
            }
        }
        (_, Answer::Column(column)) => Planned {
            text: Cow::Owned(format!("{breaks}{}", settings.indentation(column))),
            range: spot.range.clone(),
            back: 0,
        },
        // Inside a string, nothing around the cursor goes and no indentation comes.
        (_, Answer::Keep) => Planned {
            text: Cow::Borrowed(breaks),
            range: at..at,
            back: 0,
        },
    }
}

/// `planned`, with a line holding Ruby's `end` at `column` after the new line, and the cursor
/// back on the new line (ADR 0217).
fn closed<'a>(
    planned: Planned<'a>,
    ending: &str,
    settings: Settings,
    column: usize,
) -> Planned<'a> {
    let closer = settings.indentation(column);
    let mut text = planned.text.into_owned();
    text.reserve(ending.len() + closer.len() + endwise::END.len());
    text.push_str(ending);
    text.push_str(&closer);
    text.push_str(endwise::END);
    Planned {
        text: Cow::Owned(text),
        range: planned.range,
        back: planned.back + ending.len() + closer.len() + endwise::END.len(),
    }
}

/// Where `RET` breaks the line at each of `cursors`, in order, in a buffer in `mode`: the
/// spaces and tabs around it, no further than the cursors beside it, and whether it is between
/// an opener and its closer, which Rust, TOML's arrays and the languages of ADR 0164 open a line
/// between (Ruby's, C's and C++'s too, and Bash's `{}` and `()`, ADR 0215; Dart's, ADR 0343;
/// Swift's, ADR 0346; Python's, ADR 0347; and a Justfile's, ADR 0349), in HTML and JSX a start tag and its end tag too.
pub(super) fn spots(rope: &Rope, cursors: &[usize], mode: Mode) -> Vec<Break> {
    let mut spots: Vec<Break> = Vec::with_capacity(cursors.len());
    for (index, &at) in cursors.iter().enumerate() {
        let start = rope.line_start(rope.offset_to_point(at).row);
        // The blanks between two cursors go with the first, so no two ranges overlap.
        let floor = spots
            .last()
            .map_or(start, |before: &Break| before.range.end.max(start));
        let ceiling = cursors.get(index + 1).copied().unwrap_or(usize::MAX);
        let before = if at <= floor {
            0
        } else {
            blanks_before(rope, at, floor)
        };
        let after = blanks_after(rope, at).min(ceiling.saturating_sub(at));
        let range = at - before..at + after;
        let opener = range
            .start
            .checked_sub(1)
            .and_then(|before| rope.byte_at(before));
        let closer = rope.byte_at(range.end);
        let pair = |pairs: &[(u8, u8)]| {
            opener
                .zip(closer)
                .is_some_and(|found| pairs.contains(&found))
        };
        let brackets = [(b'{', b'}'), (b'(', b')'), (b'[', b']')];
        // TOML's inline tables cannot span lines, and `(` means nothing in it; nor in JSON.
        let between = match mode {
            Mode::Rust
            | Mode::Css
            | Mode::Scss
            | Mode::Terraform
            | Mode::Graphql
            | Mode::Perl
            | Mode::TypeScript
            | Mode::Go
            | Mode::Ruby
            | Mode::C
            | Mode::Cpp
            | Mode::Dart
            | Mode::Swift
            | Mode::Java
            | Mode::CSharp
            | Mode::Kotlin
            | Mode::Groovy
            | Mode::ObjectiveC
            | Mode::Php
            | Mode::Python
            | Mode::Haskell
            | Mode::LiterateHaskell
            | Mode::Opam
            | Mode::Just => pair(&brackets),
            Mode::Bash => pair(&[(b'{', b'}'), (b'(', b')')]),
            // `(` means nothing in TeX (ADR 0389).
            Mode::Latex => pair(&[(b'{', b'}'), (b'[', b']')]),
            Mode::JavaScript | Mode::Tsx | Mode::Vue => {
                pair(&brackets) || tag_pair(rope, start, range.clone(), false)
            }
            Mode::Json => pair(&[(b'{', b'}'), (b'[', b']')]),
            Mode::Html => tag_pair(rope, start, range.clone(), true),
            Mode::Blade => pair(&brackets) || tag_pair(rope, start, range.clone(), true),
            Mode::Xml => tag_pair(rope, start, range.clone(), false),
            Mode::Toml => pair(&[(b'[', b']')]),
            _ => false,
        };
        spots.push(Break { range, between });
    }
    spots
}

/// The most bytes read before a cursor to find the start tag it follows: a longer tag is not
/// one whose element `RET` opens a line in.
const TAG_SCAN: usize = 256;

/// Whether `blanks`, the spaces and tabs around a cursor on the line that starts at
/// `line_start`, sit between a start tag that ends just before them and the end tag of the
/// same element just after them, as `<li>|</li>` (ADR 0164). Names compare as the lexer reads
/// them: ignoring case in HTML; a void element has no end tag to sit before.
fn tag_pair(rope: &Rope, line_start: usize, blanks: Range<usize>, html: bool) -> bool {
    if blanks.start == 0 || rope.byte_at(blanks.start - 1) != Some(b'>') {
        return false;
    }
    let mut before = [0; TAG_SCAN];
    let from = rope.clip_offset(
        blanks.start.saturating_sub(TAG_SCAN).max(line_start),
        Bias::Right,
    );
    let before = read_into(rope, from..blanks.start, &mut before);
    let mut after = [0; TAG_SCAN];
    let to = rope.clip_offset((blanks.end + TAG_SCAN).min(rope.len()), Bias::Left);
    let after = read_into(rope, blanks.end..to, &mut after);
    // The start tag: the last `<` before, its name, and no `/>`.
    let Some(open) = before.iter().rposition(|&byte| byte == b'<') else {
        return false;
    };
    if before.ends_with(b"/>") {
        return false;
    }
    let Some(name) = indent::tag_name_of(&before[open + 1..]) else {
        return false;
    };
    if html && indent::is_void(&name.to_ascii_lowercase()) {
        return false;
    }
    let Some(rest) = after.strip_prefix(b"</") else {
        return false;
    };
    let Some(closing) = indent::tag_name_of(rest) else {
        return false;
    };
    let same = if html {
        closing.eq_ignore_ascii_case(name)
    } else {
        closing == name
    };
    same && rest[closing.len()..].trim_ascii_start().starts_with(b">")
}

/// The bytes of `range`, at most `buffer`'s length of them from its start, copied into
/// `buffer`.
fn read_into<'a>(rope: &Rope, range: Range<usize>, buffer: &'a mut [u8]) -> &'a [u8] {
    let mut len = 0;
    for chunk in rope.chunks_in_range(range) {
        let take = chunk.len().min(buffer.len() - len);
        buffer[len..len + take].copy_from_slice(&chunk.as_bytes()[..take]);
        len += take;
        if len == buffer.len() {
            break;
        }
    }
    &buffer[..len]
}

/// In Markdown, two spaces or more at the end of a line of text break it (ADR 0113 keeps them
/// too): a cursor after them at the line's end, outside a fenced code block, keeps them.
fn keep_hard_breaks(
    rope: &Rope,
    settings: Settings,
    cursors: &[usize],
    spots: &mut [Break],
    mode: Mode,
) {
    if mode != Mode::Markdown {
        return;
    }
    let ends_line = |at: usize| matches!(rope.byte_at(at), None | Some(b'\n' | b'\r'));
    let breaking: Vec<usize> = cursors
        .iter()
        .zip(spots.iter())
        .enumerate()
        .filter_map(|(index, (&at, spot))| {
            let trimmed = at - spot.range.start;
            let spaces = trimmed >= 2
                && text_of(rope, spot.range.start..at)
                    .bytes()
                    .all(|b| b == b' ');
            let text_before = spot.range.start > rope.line_start(rope.offset_to_point(at).row);
            (spaces && text_before && ends_line(spot.range.end)).then_some(index)
        })
        .collect();
    if breaking.is_empty() {
        return;
    }
    let offsets: Vec<usize> = breaking.iter().map(|&index| cursors[index]).collect();
    let fenced = indent::markdown_fenced(rope, settings, &offsets);
    for (index, fenced) in breaking.into_iter().zip(fenced) {
        if !fenced {
            spots[index].range.start = cursors[index];
        }
    }
}

/// The spaces and tabs just after `at`, in bytes, reading at most [`SCAN`] of them. A blank a
/// combining mark is on is the mark's base, not a blank: it stays, with what follows it.
pub(super) fn blanks_after(rope: &Rope, at: usize) -> usize {
    let run = blank_run_after(rope, at);
    let next = rope.clip_offset(at + run + 4, Bias::Left);
    let marked = text_of(rope, at + run..next)
        .chars()
        .next()
        .is_some_and(crate::display_map::cell::is_mark);
    if marked { run.saturating_sub(1) } else { run }
}

/// The spaces and tabs just after `at`, in bytes, reading at most [`SCAN`] of them.
fn blank_run_after(rope: &Rope, at: usize) -> usize {
    let to = rope.clip_offset((at + SCAN).min(rope.len()), Bias::Left);
    let mut blanks = 0;
    for chunk in rope.chunks_in_range(at..to) {
        let run = chunk
            .bytes()
            .take_while(|&byte| matches!(byte, b' ' | b'\t'))
            .count();
        blanks += run;
        if run < chunk.len() {
            break;
        }
    }
    blanks
}
