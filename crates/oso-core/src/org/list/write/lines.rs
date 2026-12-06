//! The lines of a plain list as Org 9.8's list functions change them (ADR 0228, Org's `TAB`
//! indentation), with the cursors on them moving as Emacs moves its markers, and indentation
//! written with tabs where Emacs's `indent-tabs-mode` puts them.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - Costs the lines copied once, and each change the length of its line.

use std::ops::Range;

/// The columns a tab indents to the next multiple of, as Org's `tab-width`.
const TAB_WIDTH: usize = 8;

/// The lines of a list, from its first item's line to its end, with the cursors on them, as
/// Org's list functions change them.
pub(crate) struct Lines {
    /// Where each line started in the text before any change.
    pub(super) starts: Vec<usize>,
    /// Each line's text now, without its line break.
    pub(super) lines: Vec<String>,
    /// Where the lines ended in the text, after the last one's text.
    end: usize,
    /// The cursors: on a line, as (line, byte in it), or off the lines, at an offset.
    cursors: Vec<Cursor>,
}

#[derive(Clone, Copy)]
enum Cursor {
    On(usize, usize),
    Off(usize),
}

impl Lines {
    /// The lines of `text` that start from `start`, the start of a line, and before `end`, and
    /// `cursors` in it.
    pub(crate) fn new(text: &str, start: usize, end: usize, cursors: &[usize]) -> Self {
        let mut starts = Vec::new();
        let mut lines = Vec::new();
        let mut at = start;
        let mut last_end = start;
        loop {
            let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
            starts.push(at);
            lines.push(text[at..line_end].to_owned());
            last_end = last_end.max(line_end);
            if line_end >= text.len() || line_end + 1 >= end {
                break;
            }
            at = line_end + 1;
        }
        let cursors = cursors
            .iter()
            .map(|&cursor| {
                if cursor < start || cursor > last_end {
                    return Cursor::Off(cursor);
                }
                let row = starts.partition_point(|&line| line <= cursor) - 1;
                Cursor::On(row, cursor - starts[row])
            })
            .collect();
        Self {
            starts,
            lines,
            end: last_end,
            cursors,
        }
    }

    /// Writes the lines back into `text`, which they were read from, and gives where the
    /// cursors are in it now.
    pub(crate) fn finish(self, text: &mut String) -> Vec<usize> {
        let start = self.starts[0];
        let joined = self.lines.join("\n");
        let shift = joined.len().cast_signed() - (self.end - start).cast_signed();
        text.replace_range(start..self.end, &joined);
        let mut news = Vec::with_capacity(self.lines.len());
        let mut at = start;
        for line in &self.lines {
            news.push(at);
            at += line.len() + 1;
        }
        self.cursors
            .iter()
            .map(|&cursor| match cursor {
                Cursor::On(row, column) => news[row] + column,
                Cursor::Off(at) if at > self.end => (at.cast_signed() + shift).cast_unsigned(),
                Cursor::Off(at) => at,
            })
            .collect()
    }

    /// The cursors on line `row`, by their byte in it.
    pub(super) fn cursors_on(&mut self, row: usize) -> impl Iterator<Item = &mut usize> {
        self.cursors
            .iter_mut()
            .filter_map(move |cursor| match cursor {
                Cursor::On(line, column) if *line == row => Some(column),
                _ => None,
            })
    }

    /// Replaces line `row` with `text`, the cursors on it going to its start, as Emacs's
    /// `delete-region` of the line then insertions at point; the cursor `moved`, the one
    /// inserting, if it is on the line, ends after the text.
    pub(crate) fn rewrite(&mut self, row: usize, text: &str, moved: Option<usize>) {
        self.lines[row] = text.to_owned();
        for column in self.cursors_on(row) {
            *column = 0;
        }
        if let Some(Cursor::On(line, column)) = moved.and_then(|index| self.cursors.get_mut(index))
            && *line == row
        {
            *column = text.len();
        }
    }

    /// The line that started at `pos`, or the one `pos` is in.
    pub(super) fn row(&self, pos: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= pos)
            .saturating_sub(1)
    }

    /// Deletes `range` of line `row`: cursors inside go to its start, those after move back.
    pub(super) fn delete(&mut self, row: usize, range: Range<usize>) {
        self.lines[row].replace_range(range.clone(), "");
        for column in self.cursors_on(row) {
            if *column > range.start {
                *column = if *column <= range.end {
                    range.start
                } else {
                    *column - range.len()
                };
            }
        }
    }

    /// Inserts `text` at `at` in line `row`. Cursors after it move on, and those at it too if
    /// `before_cursors`, as `insert-before-markers`.
    pub(super) fn insert(&mut self, row: usize, at: usize, text: &str, before_cursors: bool) {
        self.lines[row].insert_str(at, text);
        for column in self.cursors_on(row) {
            if *column > at || (before_cursors && *column == at) {
                *column += text.len();
            }
        }
    }

    /// Replaces `range` of line `row` with `text`, as `replace-match`: cursors inside go to
    /// its start, those at its end or after move with the text.
    pub(super) fn replace(&mut self, row: usize, range: Range<usize>, text: &str) {
        self.lines[row].replace_range(range.clone(), text);
        for column in self.cursors_on(row) {
            if *column > range.start {
                *column = if *column >= range.end {
                    *column + text.len() - range.len()
                } else {
                    range.start
                };
            }
        }
    }

    /// Indents line `row` to `column` from its start, as Emacs's `indent-to` from column 0.
    pub(super) fn indent_from_start(&mut self, row: usize, column: usize) {
        self.insert(row, 0, &indentation_text(0, column), false);
    }

    /// Indents line `row` to `column`, as Emacs's `indent-line-to`.
    pub(super) fn indent_line_to(&mut self, row: usize, column: usize) {
        let line = &self.lines[row];
        let blank = line
            .bytes()
            .take_while(|&byte| byte == b' ' || byte == b'\t')
            .count();
        let current = columns(&line[..blank]);
        if current < column {
            let mut at = blank;
            let mut from = current;
            if column - (current / TAB_WIDTH) * TAB_WIDTH >= TAB_WIDTH {
                // The spaces before the end of the indentation go first.
                let spaces = line[..blank]
                    .bytes()
                    .rev()
                    .take_while(|&b| b == b' ')
                    .count();
                self.delete(row, blank - spaces..blank);
                at = blank - spaces;
                from = columns(&self.lines[row][..at]);
            }
            self.insert(row, at, &indentation_text(from, column), false);
        } else if current > column {
            // To the column, a tab that spans it turned into spaces, then the rest goes.
            let mut at = 0;
            let mut reached = 0;
            for byte in line[..blank].bytes() {
                let next = if byte == b'\t' {
                    (reached / TAB_WIDTH + 1) * TAB_WIDTH
                } else {
                    reached + 1
                };
                if next > column {
                    break;
                }
                reached = next;
                at += 1;
            }
            if reached < column {
                // A tab spans the column: it becomes spaces up to it.
                self.replace(row, at..at + 1, &" ".repeat(next_tab(reached) - reached));
            }
            let at = at + (column - reached);
            let blank = self.lines[row]
                .bytes()
                .take_while(|&byte| byte == b' ' || byte == b'\t')
                .count();
            self.delete(row, at..blank);
        }
    }
}

/// The columns `blank`, spaces and tabs, takes from column 0.
pub(super) fn columns(blank: &str) -> usize {
    blank.bytes().fold(0, |column, byte| {
        if byte == b'\t' {
            next_tab(column)
        } else {
            column + 1
        }
    })
}

fn next_tab(column: usize) -> usize {
    (column / TAB_WIDTH + 1) * TAB_WIDTH
}

/// What Emacs's `indent-to` inserts from column `from` to `to`, with tabs as
/// `indent-tabs-mode` puts them.
fn indentation_text(from: usize, to: usize) -> String {
    if to <= from {
        return String::new();
    }
    let tabs = to / TAB_WIDTH - from / TAB_WIDTH;
    let from = if tabs > 0 {
        (to / TAB_WIDTH) * TAB_WIDTH
    } else {
        from
    };
    format!("{}{}", "\t".repeat(tabs), " ".repeat(to - from))
}
