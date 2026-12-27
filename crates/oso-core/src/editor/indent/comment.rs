//! Comments at every cursor (ADR 0224): `comment-dwim` (`M-;`), `comment-line` (`C-x C-;`),
//! `comment-region`, `uncomment-region` and `comment-kill` (`C-u M-;`), as Emacs's
//! `newcomment.el` does them with its default `comment-style`, `indent`.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.
//!
//! - A mode comments with its line comment, `//`, `#` or `%`, or with none, its block comment,
//!   `/* */` or `<!-- -->`, around each line. JSON, the text modes and internal buffers have no
//!   comment syntax.
//! - A region's lines are commented at the least indentation among them, each marker followed by
//!   one space; uncommenting removes a marker and one space after it. Lines of only spaces and
//!   tabs are left as they are. Lines are commented when any of them is not, and uncommented when
//!   every one is, judged by the marker after a line's indentation alone, so a line inside a
//!   string that starts with one counts as commented.
//! - A line's own comment, for `M-;` and `comment-kill`, is the first marker on it outside a
//!   string, as `sexp` reads strings and comments.
//! - Every change of one command is one edit, one undo step. What the lines cost to read is
//!   bounded as `indent-region`'s is.

use std::fmt;
use std::ops::Range;

use super::leads::{Lead, leads_of, read_cost};
use super::region::{MAX_CHANGED_LINES, REGION_INSERT, REGION_LIMIT, join_runs, region_rows};
use super::{blanks_before, leading, reindenting};
use crate::buffer::{Buffer, EditError, Mode, Replacement};
use crate::display_map::TabWidth;
use crate::editor::Editor;
use crate::indent::{Answer, Budget, Line};
use crate::kill::Direction;
use crate::motion::WalkBudget;
use crate::rope::Rope;
use crate::selection::Selection;
use crate::sexp::Parts;

mod line;
mod part;

use line::{column_offset, comment_end, commented, find_comment, lines_from, uncommented};
use part::reading;

/// What `comment-region` and its kin do to the lines of a region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentAct {
    /// Comment every line, even one already commented, as `comment-region`.
    Comment,
    /// Uncomment every commented line, as `uncomment-region`.
    Uncomment,
    /// Uncomment if every line is commented, and comment otherwise, as
    /// `comment-or-uncomment-region`.
    Toggle,
}

/// Why a comment command changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentError {
    /// The buffer's mode has no comment syntax.
    NoSyntax,
    /// A cursor has no mark, so no region.
    NoMark,
    /// The lines hold more than one command may read on the UI thread.
    TooLarge,
    /// More text would go in than one command may insert.
    TooMuchText,
    /// The edit failed.
    Edit(EditError),
}

impl fmt::Display for CommentError {
    /// The message Emacs shows, where it has one.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSyntax => f.write_str("No comment syntax is defined in this mode"),
            Self::NoMark => f.write_str("The mark is not set now"),
            Self::TooLarge => f.write_str("Region too large to comment"),
            Self::TooMuchText => f.write_str("Too much text to insert"),
            Self::Edit(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for CommentError {}

impl From<EditError> for CommentError {
    fn from(error: EditError) -> Self {
        Self::Edit(error)
    }
}

/// A mode's comment markers: a line comment's start with no end, or a block comment's both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Markers {
    start: &'static str,
    end: &'static str,
}

impl Markers {
    /// Whether the markers are a block comment's, which wraps each line.
    fn block(self) -> bool {
        !self.end.is_empty()
    }
}

/// The comment markers of `buffer`'s mode, none in JSON, the text modes and internal buffers.
fn markers_of(buffer: &Buffer) -> Result<Markers, CommentError> {
    let (start, end) = match buffer.mode() {
        _ if buffer.is_internal() => return Err(CommentError::NoSyntax),
        Mode::Rust
        | Mode::Go
        | Mode::JavaScript
        | Mode::TypeScript
        | Mode::Tsx
        | Mode::C
        | Mode::Cpp
        | Mode::Swift
        | Mode::Dart
        | Mode::Java
        | Mode::Kotlin
        | Mode::Groovy
        | Mode::ObjectiveC
        | Mode::Php => ("//", ""),
        Mode::Ruby
        | Mode::Bash
        | Mode::Toml
        | Mode::Yaml
        | Mode::Python
        | Mode::Makefile
        | Mode::Dockerfile
        | Mode::Just => ("#", ""),
        Mode::Latex => ("%", ""),
        // ADR 0228. A Lisp line commented whole takes `;;`, as Emacs's `comment-region` writes
        // it.
        Mode::EmacsLisp => (";;", ""),
        Mode::Lua | Mode::Sql => ("--", ""),
        Mode::Css => ("/*", "*/"),
        // A Vue component's script and style have their own (ADR 0367): `part::reading`.
        Mode::Html | Mode::Xml | Mode::Vue | Mode::Markdown => ("<!--", "-->"),
        _ => return Err(CommentError::NoSyntax),
    };
    Ok(Markers { start, end })
}

/// What a cursor asks of its lines.
#[derive(Clone, Debug)]
enum Ask {
    /// These rows, commented or uncommented together.
    Rows(Range<usize>),
    /// `M-;` with no region on this row: a comment to add, start or go to.
    Line(usize),
}

/// The edits a command makes, as ranges into one string of new texts, and where `M-;` puts the
/// cursor on each row it asked a line of: an offset from the row's start once edited.
struct Planned {
    texts: String,
    edits: Vec<(Range<usize>, Range<usize>)>,
    spots: Vec<(usize, usize)>,
    limit: usize,
}

impl Planned {
    fn new(limit: usize) -> Self {
        Self {
            texts: String::new(),
            edits: Vec::new(),
            spots: Vec::new(),
            limit: limit.min(REGION_INSERT),
        }
    }

    /// Replaces `range` by `text`, within the limits of one command.
    fn push(&mut self, range: Range<usize>, text: &str) -> Result<(), CommentError> {
        let from = self.texts.len();
        if from + text.len() > self.limit {
            return Err(CommentError::TooMuchText);
        }
        // Each is a splice, as each line `indent-region` changes is: a block comment's line is two.
        if self.edits.len() == MAX_CHANGED_LINES {
            return Err(CommentError::TooLarge);
        }
        self.texts.push_str(text);
        self.edits.push((range, from..self.texts.len()));
        Ok(())
    }
}

impl Editor {
    /// `comment-region` and `uncomment-region`, or with [`CommentAct::Toggle`]
    /// `comment-or-uncomment-region`: changes the lines of each cursor's region, shown or not,
    /// as `act` says; overlapping regions' lines are decided together. A region's lines are those
    /// `indent-region` reindents. One edit, which inserts at most `limit` bytes.
    ///
    /// # Errors
    ///
    /// Nothing changes: no comment syntax in the buffer's mode, a cursor with no mark, a
    /// read-only buffer, or regions past what one command may read or insert.
    pub fn comment_region(&mut self, act: CommentAct, limit: usize) -> Result<(), CommentError> {
        let (window, buffer) = self.current();
        let markers = markers_of(buffer)?;
        let set = &window.selections;
        if set.iter().any(|selection| selection.mark.is_none()) {
            return Err(CommentError::NoMark);
        }
        let rope = buffer.text();
        let asks = set
            .iter()
            .filter_map(|selection| region_rows(rope, selection.range(), true).map(Ask::Rows))
            .collect();
        let planned = self.comment_plan(markers, asks, act, limit)?;
        self.apply_comment_plan(planned)
    }

    /// `M-;` (`comment-dwim`), at each cursor: with its region shown and not empty, comments its
    /// lines, or uncomments them if every one is commented. With none, on a line with code, goes
    /// to the text of the line's comment, or adds one a space after the code and goes into it; on
    /// a blank line, indents it as the mode's rules say and starts a comment. One edit, which
    /// inserts at most `limit` bytes.
    ///
    /// # Errors
    ///
    /// As [`Editor::comment_region`], but for the mark.
    pub fn comment_dwim(&mut self, limit: usize) -> Result<(), CommentError> {
        let (window, buffer) = self.current();
        let markers = markers_of(buffer)?;
        let rope = buffer.text();
        let set = &window.selections;
        let shown = set.mark_active().is_active();
        let mut asks = Vec::with_capacity(set.len());
        let mut rows = Vec::with_capacity(set.len());
        for selection in set.iter() {
            if shown && !selection.range().is_empty() {
                asks.extend(region_rows(rope, selection.range(), true).map(Ask::Rows));
                rows.push(None);
            } else {
                let row = rope.offset_to_point(selection.cursor).row;
                asks.push(Ask::Line(row));
                rows.push(Some(row));
            }
        }
        let planned = self.comment_plan(markers, asks, CommentAct::Toggle, limit)?;
        let spots = planned.spots.clone();
        self.apply_comment_plan(planned)?;
        self.move_comment_cursors(&rows, |rope, row| {
            let at = spots.binary_search_by_key(&row, |&(row, _)| row).ok()?;
            Some((rope.line_start(row) + spots[at].1).min(rope.line_end(row)))
        });
        Ok(())
    }

    /// `C-x C-;` (`comment-line`), at each cursor: with its region shown and not empty, comments
    /// or uncomments its lines as `comment-dwim` does and stays. With none, does so to `count`
    /// lines from the cursor's, then goes to the indentation of the line after them; a negative
    /// `count` takes its line and the ones before it, and goes to the line before them. One edit.
    ///
    /// # Errors
    ///
    /// As [`Editor::comment_dwim`].
    pub fn comment_line(&mut self, count: isize, limit: usize) -> Result<(), CommentError> {
        let (window, buffer) = self.current();
        let markers = markers_of(buffer)?;
        let rope = buffer.text();
        let set = &window.selections;
        let shown = set.mark_active().is_active();
        let last = rope.offset_to_point(rope.len()).row;
        let tab_width = buffer.tab_width();
        let mut asks = Vec::with_capacity(set.len());
        let mut rows = Vec::with_capacity(set.len());
        for selection in set.iter() {
            if shown && !selection.range().is_empty() {
                asks.extend(region_rows(rope, selection.range(), true).map(Ask::Rows));
                rows.push(None);
                continue;
            }
            let row = rope.offset_to_point(selection.cursor).row;
            let (span, to) = lines_from(row, count, last);
            asks.extend((!span.is_empty()).then_some(Ask::Rows(span)));
            rows.push(to);
        }
        let planned = self.comment_plan(markers, asks, CommentAct::Toggle, limit)?;
        self.apply_comment_plan(planned)?;
        self.move_comment_cursors(&rows, |rope, to| {
            if to > last {
                return Some(rope.len());
            }
            let start = rope.line_start(to);
            Some(start + leading(rope, start, tab_width).0)
        });
        Ok(())
    }

    /// `C-u M-;` (`comment-kill`): kills the comment of `count` lines from each cursor's, with
    /// the spaces and tabs before it, as `C-k` kills; a negative `count` takes the cursor's line
    /// and the ones before it. A line with no comment is left as it is.
    ///
    /// # Errors
    ///
    /// Nothing changes: no comment syntax in the buffer's mode, or lines past what one command
    /// may read. In a read-only buffer the comments go to the ring and the error says so, as
    /// `C-k`'s does.
    pub fn comment_kill(&mut self, count: isize) -> Result<(), CommentError> {
        let (window, buffer) = self.current();
        let markers = markers_of(buffer)?;
        let rope = buffer.text();
        let last = rope.offset_to_point(rope.len()).row;
        let asks = (window.selections.iter())
            .map(|selection| {
                let row = rope.offset_to_point(selection.cursor).row;
                Ask::Rows(lines_from(row, count, last).0)
            })
            .collect();
        let (runs, _) = arrange(asks);
        if read_cost(rope, &runs) > REGION_LIMIT {
            return Err(CommentError::TooLarge);
        }
        let mut leads = Vec::new();
        for run in runs {
            leads_of(rope, run, buffer.tab_width(), &mut leads);
        }
        let display = buffer.display();
        let unread = buffer.mode() == Mode::Markdown;
        let mut budget = WalkBudget::for_cursors(leads.len());
        let mut parts = Parts::new();
        let kills: Vec<Range<usize>> = (leads.iter())
            .filter(|lead| !lead.blank && !lead.long)
            .filter_map(|lead| {
                let (markers, syntax) =
                    reading(buffer, &display, markers, lead.text_end, &mut parts)?;
                let at = find_comment(rope, &syntax, lead, markers, unread, &mut budget)?;
                let end = comment_end(rope, lead, at, markers);
                Some(at - blanks_before(rope, at, lead.start)..end)
            })
            .collect();
        // Past the budget a line's comment may have gone unseen: nothing is killed.
        if budget.is_spent() || parts.is_spent() || kills.len() > MAX_CHANGED_LINES {
            return Err(CommentError::TooLarge);
        }
        if kills.is_empty() {
            return Ok(());
        }
        self.kill(kills, Direction::Forward, false)?;
        Ok(())
    }

    /// What `asks` change in the selected window's buffer, overlapping rows decided together.
    fn comment_plan(
        &self,
        markers: Markers,
        asks: Vec<Ask>,
        act: CommentAct,
        limit: usize,
    ) -> Result<Planned, CommentError> {
        let buffer = self.current().1;
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason).into());
        }
        let rope = buffer.text();
        let (runs, lines) = arrange(asks);
        let mut read: Vec<Range<usize>> = lines.iter().map(|&row| row..row + 1).collect();
        read.extend(runs.iter().cloned());
        if read_cost(rope, &read) > REGION_LIMIT {
            return Err(CommentError::TooLarge);
        }
        let tab_width = buffer.tab_width();
        let mut planned = Planned::new(limit);
        let mut leads = Vec::new();
        let display = buffer.display();
        let mut parts = Parts::new();
        for run in runs {
            // A region is commented as its first line is.
            let start = rope.line_start(run.start);
            let (markers, _) = reading(buffer, &display, markers, start, &mut parts)
                .ok_or(CommentError::TooLarge)?;
            leads.clear();
            leads_of(rope, run, tab_width, &mut leads);
            region_edits(rope, tab_width, markers, &leads, act, &mut planned)?;
        }
        if !lines.is_empty() {
            dwim_edits(buffer, markers, &lines, &mut planned)?;
        }
        Ok(planned)
    }

    /// Makes the edits of `planned` in the selected window's buffer, as one edit.
    fn apply_comment_plan(&mut self, mut planned: Planned) -> Result<(), CommentError> {
        if planned.edits.is_empty() {
            return Ok(());
        }
        planned.edits.sort_by_key(|(range, _)| range.start);
        let id = self.current().0.buffer();
        let edits: Vec<_> = (planned.edits.into_iter())
            .map(|(range, text)| Replacement {
                range,
                text: &planned.texts[text],
            })
            .collect();
        self.apply_edits(id, &edits)?;
        Ok(())
    }

    /// Moves each selection of the selected window whose entry of `rows` is a row to where
    /// `to` says in the edited text, if anywhere; `rows` has one entry a selection, as they
    /// were before the edit.
    fn move_comment_cursors(
        &mut self,
        rows: &[Option<usize>],
        to: impl Fn(&Rope, usize) -> Option<usize>,
    ) {
        let (window, buffer) = self.current_mut();
        if rows.len() != window.selections.len() {
            return;
        }
        let rope = buffer.text();
        let mut rows = rows.iter();
        window.selections.update(|selection: &mut Selection| {
            if let Some(&Some(row)) = rows.next()
                && let Some(at) = to(rope, row)
            {
                selection.move_to(at.min(rope.len()));
            }
            Ok::<(), ()>(())
        });
    }
}

/// The rows of `asks`: those asked together, overlapping ones joined, in order, and the rows of
/// `M-;` with no region that no such run holds, in order, each once.
fn arrange(asks: Vec<Ask>) -> (Vec<Range<usize>>, Vec<usize>) {
    let mut spans = Vec::new();
    let mut lines = Vec::new();
    for ask in asks {
        match ask {
            Ask::Rows(rows) if !rows.is_empty() => spans.push(rows),
            Ask::Rows(_) => {}
            Ask::Line(row) => lines.push(row),
        }
    }
    let runs = join_runs(spans);
    lines.sort_unstable();
    lines.dedup();
    lines.retain(|row| {
        let at = runs.partition_point(|run| run.end <= *row);
        runs.get(at).is_none_or(|run| !run.contains(row))
    });
    (runs, lines)
}

/// Comments or uncomments `leads`, one run of a region's lines, as `act` says.
fn region_edits(
    rope: &Rope,
    tab_width: TabWidth,
    markers: Markers,
    leads: &[Lead],
    act: CommentAct,
    planned: &mut Planned,
) -> Result<(), CommentError> {
    // A line whose indentation is longer than the scan reads is left as it is.
    let lines: Vec<&Lead> = (leads.iter())
        .filter(|lead| !lead.blank && !lead.long)
        .collect();
    // Commenting changes every line with text: one past the bound is refused before any is read.
    let edits = if markers.block() { 2 } else { 1 };
    if act != CommentAct::Uncomment
        && planned.edits.len() + lines.len().saturating_mul(edits) > MAX_CHANGED_LINES
    {
        return Err(CommentError::TooLarge);
    }
    let uncomment = match act {
        CommentAct::Comment => false,
        CommentAct::Uncomment => true,
        CommentAct::Toggle => (lines.iter()).all(|lead| commented(rope, lead, markers)),
    };
    if uncomment {
        for lead in lines {
            for range in uncommented(rope, lead, markers) {
                planned.push(range, "")?;
            }
        }
        return Ok(());
    }
    let Some(least) = lines.iter().map(|lead| lead.column).min() else {
        return Ok(());
    };
    let start = format!("{} ", markers.start);
    let end = format!(" {}", markers.end);
    for lead in lines {
        let at = column_offset(rope, lead, least, tab_width);
        planned.push(at..at, &start)?;
        if markers.block() {
            planned.push(lead.text_end..lead.text_end, &end)?;
        }
    }
    Ok(())
}

/// The edits of `M-;` on `rows`, each with no region, in order: their spots go to `planned`.
fn dwim_edits(
    buffer: &Buffer,
    markers: Markers,
    rows: &[usize],
    planned: &mut Planned,
) -> Result<(), CommentError> {
    let rope = buffer.text();
    let mut leads = Vec::with_capacity(rows.len());
    for &row in rows {
        leads_of(rope, row..row + 1, buffer.tab_width(), &mut leads);
    }
    let columns = blank_columns(buffer, &leads);
    let display = buffer.display();
    let unread = buffer.mode() == Mode::Markdown;
    let mut budget = WalkBudget::for_cursors(leads.len());
    let mut parts = Parts::new();
    let settings = buffer.indent_settings();
    for (lead, column) in leads.iter().zip(columns) {
        if lead.long {
            continue;
        }
        // A comment after the code goes by what the line ends in: PHP after `<?php`, and HTML after
        // `?>` (ADR 0366). A component's parts are whole lines.
        let (markers, syntax) = reading(buffer, &display, markers, lead.text_end, &mut parts)
            .ok_or(CommentError::TooLarge)?;
        let indented = lead.start + lead.bytes;
        let (range, mut text) = if lead.blank {
            match column {
                Some(column) => (lead.start..indented, settings.indentation(column)),
                None => (indented..indented, String::new()),
            }
        } else if let Some(at) = find_comment(rope, &syntax, lead, markers, unread, &mut budget) {
            let mut text = at + markers.start.len();
            if rope.byte_at(text) == Some(b' ') {
                text += 1;
            }
            planned.spots.push((lead.row, text - lead.start));
            continue;
        } else {
            (lead.text_end..lead.text_end, " ".to_owned())
        };
        text.push_str(markers.start);
        text.push(' ');
        let spot = range.start - lead.start + text.len();
        if markers.block() {
            text.push(' ');
            text.push_str(markers.end);
        }
        planned.push(range, &text)?;
        planned.spots.push((lead.row, spot));
    }
    // Past the budget a line's comment may have gone unseen, and a second one would be added.
    if budget.is_spent() {
        return Err(CommentError::TooLarge);
    }
    Ok(())
}

/// The column each blank line of `leads` is to be indented to by its mode's rules, if they
/// answer one; none for a line with text, or with no rules, which keeps its blanks.
fn blank_columns(buffer: &Buffer, leads: &[Lead]) -> Vec<Option<usize>> {
    let blank: Vec<Line> = (leads.iter())
        .filter(|lead| lead.blank)
        .map(|lead| Line::Row(lead.row))
        .collect();
    let answers = match reindenting(buffer) {
        Some(rules) if !blank.is_empty() => rules(
            buffer.text(),
            buffer.indent_settings(),
            &blank,
            &mut Budget::new(),
        ),
        _ => Vec::new(),
    };
    let mut answers = answers.into_iter();
    (leads.iter())
        .map(|lead| match lead.blank.then(|| answers.next()).flatten() {
            Some(Answer::Column(column)) => Some(column),
            Some(Answer::Keep) | None => None,
        })
        .collect()
}

#[cfg(test)]
mod tests;
