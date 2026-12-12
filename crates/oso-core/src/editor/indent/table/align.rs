//! A table's rows aligned, text to text (ADR 0286, PR 2): the cells of each column padded to
//! the widest of them in display cells, a full-width character counting two, between pipes
//! that line up. GFM's tables are the one style so far; Org's can be another, as the rows are
//! read and written through [`Style`].
//!
//! Must not depend on: the editor's state, its buffers, windows or cursors; it maps lines to
//! lines.
//!
//! - A row is a line whose first byte past its spaces and tabs is `|`. Its cells are what lies
//!   between its pipes, a `\` escaping the byte after it, so `\|` is text. What follows the
//!   last pipe is a cell unless it is blank.
//! - A separator row is one whose every cell is dashes with a colon at either end or none. It
//!   keeps its colons, and its dashes fill the column; the colons say how the column's other
//!   cells are padded: to the right with none or a colon on the left, to the left with one on
//!   the right, and on both sides with both.
//! - Every row gets as many cells as the widest, and the first row's indentation.
//! - A tab in a cell counts as one cell, as its width depends on where it lands.

use std::ops::Range;

use crate::display_map::Clusters;

/// How a table's rows are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// GitHub-flavored Markdown's: `| a | b |`, and `| --- | :-: |` under the header.
    Gfm,
}

/// The fewest dashes a separator's cell is given, as GFM's own examples have.
const MIN_WIDTH: usize = 3;

/// How a column's cells are padded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    /// No colon: to the right.
    Default,
    Left,
    Right,
    Center,
}

/// A cell of a row, by its bytes in the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    /// From past its opening pipe to its closing pipe, or the line's end.
    pub(crate) span: Range<usize>,
    /// Its text, without the blanks around it.
    pub(crate) text: Range<usize>,
}

/// Whether `line` is a row of a table in `style`.
pub(crate) fn is_row(line: &str, style: Style) -> bool {
    match style {
        Style::Gfm => line.trim_start_matches([' ', '\t']).starts_with('|'),
    }
}

/// Where `line`, a row, starts past its indentation, and its cells.
pub(crate) fn cells(line: &str) -> (usize, Vec<Cell>) {
    let bytes = line.as_bytes();
    let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut cells = Vec::new();
    let mut start = lead + 1;
    let mut at = start;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b'|' => {
                cells.push(cell(line, start..at));
                start = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    let rest = start.min(line.len())..line.len();
    if !line[rest.clone()].trim_matches([' ', '\t']).is_empty() {
        cells.push(cell(line, rest));
    }
    (lead, cells)
}

/// The cell whose bytes between its pipes are `span`.
fn cell(line: &str, span: Range<usize>) -> Cell {
    let inner = &line[span.clone()];
    let start = span.start + (inner.len() - inner.trim_start_matches([' ', '\t']).len());
    let end = span.start + inner.trim_end_matches([' ', '\t']).len();
    Cell {
        text: start.min(end)..end,
        span,
    }
}

/// How a separator's cell `text` aligns its column, if it is one.
fn separator(text: &str) -> Option<Align> {
    let left = text.starts_with(':');
    let right = text.len() > usize::from(left) && text.ends_with(':');
    let dashes = &text[usize::from(left)..text.len() - usize::from(right)];
    if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
        return None;
    }
    Some(match (left, right) {
        (false, false) => Align::Default,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        (true, true) => Align::Center,
    })
}

/// How many cells `text` takes on screen, a tab one.
pub(crate) fn width(text: &str) -> usize {
    Clusters::new(text)
        .map(|(_, cluster, _, cells)| if cluster == "\t" { 1 } else { cells })
        .sum()
}

/// A table's rows aligned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Aligned {
    /// The rows, without line breaks.
    pub(crate) lines: Vec<String>,
    /// For each row, where each of its cells' text starts.
    pub(crate) starts: Vec<Vec<usize>>,
}

/// `lines`, the rows of one table, aligned in `style`.
pub(crate) fn align(lines: &[&str], style: Style) -> Aligned {
    let Style::Gfm = style;
    let rows: Vec<(usize, Vec<Cell>)> = lines.iter().map(|line| cells(line)).collect();
    let indent = match (lines.first(), rows.first()) {
        (Some(line), Some(&(lead, _))) => &line[..lead],
        _ => "",
    };
    let columns = rows.iter().map(|(_, cells)| cells.len()).max().unwrap_or(0);
    let texts: Vec<Vec<&str>> = lines
        .iter()
        .zip(&rows)
        .map(|(line, (_, cells))| cells.iter().map(|cell| &line[cell.text.clone()]).collect())
        .collect();
    let separators: Vec<Option<Vec<Align>>> = texts
        .iter()
        .map(|texts| {
            let aligns: Option<Vec<Align>> = texts.iter().map(|text| separator(text)).collect();
            aligns.filter(|aligns| !aligns.is_empty())
        })
        .collect();
    // The first separator's colons say how each column is padded.
    let mut aligns = vec![Align::Default; columns];
    if let Some(first) = separators.iter().flatten().next() {
        aligns[..first.len()].copy_from_slice(first);
    }
    let mut widths = vec![MIN_WIDTH; columns];
    for (texts, separator) in texts.iter().zip(&separators) {
        if separator.is_none() {
            for (width, text) in widths.iter_mut().zip(texts) {
                *width = (*width).max(self::width(text));
            }
        }
    }
    let mut aligned = Aligned {
        lines: Vec::with_capacity(lines.len()),
        starts: Vec::with_capacity(lines.len()),
    };
    for (texts, separator) in texts.iter().zip(&separators) {
        let mut line = String::from(indent);
        let mut starts = Vec::with_capacity(columns);
        for column in 0..columns {
            line.push_str("| ");
            starts.push(line.len());
            let width = widths[column];
            match separator {
                Some(own) => {
                    let align = own.get(column).copied().unwrap_or(Align::Default);
                    line.push_str(&rule(align, width));
                }
                None => {
                    let text = texts.get(column).copied().unwrap_or("");
                    pad(&mut line, text, width, aligns[column]);
                }
            }
            line.push(' ');
        }
        line.push('|');
        aligned.lines.push(line);
        aligned.starts.push(starts);
    }
    aligned
}

/// A separator's cell `width` wide, with `align`'s colons.
fn rule(align: Align, width: usize) -> String {
    let (left, right) = match align {
        Align::Default => (false, false),
        Align::Left => (true, false),
        Align::Right => (false, true),
        Align::Center => (true, true),
    };
    let dashes = width - usize::from(left) - usize::from(right);
    let mut rule = String::with_capacity(width);
    if left {
        rule.push(':');
    }
    rule.extend(std::iter::repeat_n('-', dashes));
    if right {
        rule.push(':');
    }
    rule
}

/// Pushes `text` padded to `width` cells as `align` says.
fn pad(line: &mut String, text: &str, width: usize, align: Align) {
    let gap = width.saturating_sub(self::width(text));
    let before = match align {
        Align::Default | Align::Left => 0,
        Align::Right => gap,
        Align::Center => gap / 2,
    };
    line.extend(std::iter::repeat_n(' ', before));
    line.push_str(text);
    line.extend(std::iter::repeat_n(' ', gap - before));
}

/// Where the cursor at `offset` in `line`, a row before it was aligned, goes in the row as
/// `starts` has its cells' text start: the same place in the same cell's text, the start of
/// the text from the blanks before it, its end from those after it; the indentation stays,
/// and past the last cell it goes to the line's end, `len` bytes long.
pub(crate) fn follow(line: &str, offset: usize, starts: &[usize], len: usize) -> usize {
    let (lead, cells) = cells(line);
    if offset <= lead {
        return offset.min(starts.first().map_or(len, |start| start - 2));
    }
    let Some(index) = cells.iter().rposition(|cell| cell.span.start <= offset) else {
        return starts.first().copied().unwrap_or(len);
    };
    let cell = &cells[index];
    if offset > cell.span.end {
        return len;
    }
    let Some(&start) = starts.get(index) else {
        return len;
    };
    start + offset.clamp(cell.text.start, cell.text.end) - cell.text.start
}

#[cfg(test)]
mod tests;
