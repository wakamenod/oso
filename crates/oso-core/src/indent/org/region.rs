//! Org's `C-M-\` (ADR 0228, Org's `TAB` indentation): the columns Org 9.8's
//! `org-indent-region` leaves a region's lines at, element by element over the text as it
//! changes.
//!
//! Must not depend on: `buffer`, `editor` or anything that runs.
//!
//! - Written from Org's behaviour and checked against the columns `emacs -Q --batch` left
//!   (`corpus.txt`, its `region` records); no Org Lisp is copied.
//! - Each element's first line takes the column [`super::column`]'s rule gives it at that
//!   moment, with the lines before it already changed. A paragraph's, a table's and a one-line
//!   element's lines all take it; an example block and a plain list move by as much as their
//!   first line, as a whole, keeping their inner shape; a drawer's or a block's opening and
//!   closing lines take it, and what is between is done the same way, but for an example's,
//!   a verse's and a src block's lines, which stay here: the editor then indents a src block's
//!   code by its language (`indent::org_src`, ADR 0242). An item is not moved on its own. Blank
//!   lines keep their blanks, but in what moves as a whole, where they lose them.
//! - Only indentation changes, so each line keeps its row: the section is copied once, and
//!   read again after each element that changed a line, as Org reads it again.
//! - Costs the section's length for each element that changes, within the command's budget.

use std::ops::Range;

use super::{Rule, indentation, is_lesser_block};
use crate::indent::Budget;
use crate::org::element::{Kind, Section, bounds, is_heading_line};
use crate::rope::Rope;

/// The new column of each line of `rope` from `region`'s start to its end that `C-M-\`
/// changes, in order, as (row, column); `None` if the budget runs out first.
pub(crate) fn region(
    rope: &Rope,
    region: Range<usize>,
    budget: &mut Budget,
) -> Option<Vec<(usize, usize)>> {
    let mut changed = Vec::new();
    let mut at = region.start.min(rope.len());
    let mut first = true;
    while at < region.end.min(rope.len()) || (first && at == rope.len() && region.is_empty()) {
        let range = bounds(rope, at);
        let text: String = rope.chunks_in_range(range.clone()).collect();
        let base_row = rope.offset_to_point(range.start).row;
        let start_row = rope.offset_to_point(at).row - base_row;
        // The rows of the section whose lines start before the region's end.
        let end_row = if region.end >= range.end {
            usize::MAX
        } else {
            rope.offset_to_point(region.end).row - base_row
                + usize::from(rope.line_start(rope.offset_to_point(region.end).row) < region.end)
        };
        let mut copy = Copy::new(text, budget)?;
        let end_row = end_row.min(copy.lines.len());
        if first {
            copy.indent_region(start_row, end_row, budget)?;
        } else {
            copy.indent_rows(start_row, end_row, budget)?;
        }
        for (row, (old, new)) in copy.original.iter().zip(&copy.lines).enumerate() {
            if old != new {
                changed.push((base_row + row, indentation(new)));
            }
        }
        first = false;
        if range.end <= at {
            break;
        }
        at = range.end;
    }
    Some(changed)
}

/// A section's lines as `C-M-\` changes them, and its elements as they now read.
struct Copy {
    original: Vec<String>,
    lines: Vec<String>,
    rope: Rope,
    section: Section,
    dirty: bool,
}

impl Copy {
    fn new(text: String, budget: &mut Budget) -> Option<Self> {
        if !budget.spend(text.len() + super::LINE_COST) {
            return None;
        }
        let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        let rope = Rope::from(text.as_str());
        let section = Section::read(&rope, 0..rope.len());
        Some(Self {
            original: lines.clone(),
            lines,
            rope,
            section,
            dirty: false,
        })
    }

    /// Reads the section again after a change.
    fn refresh(&mut self, budget: &mut Budget) -> Option<()> {
        if self.dirty {
            let text = self.lines.join("\n");
            if !budget.spend(text.len() + super::LINE_COST) {
                return None;
            }
            self.rope = Rope::from(text.as_str());
            self.section = Section::read(&self.rope, 0..self.rope.len());
            self.dirty = false;
        }
        Some(())
    }

    fn row_of(&self, offset: usize) -> usize {
        if offset >= self.rope.len() {
            return self.lines.len();
        }
        self.rope.offset_to_point(offset).row
    }

    fn is_blank(&self, row: usize) -> bool {
        self.lines[row]
            .bytes()
            .all(|byte| byte == b' ' || byte == b'\t')
    }

    /// The first row from `row`, before `end`, with text.
    fn skip_blank(&self, row: usize, end: usize) -> usize {
        let mut row = row;
        while row < end && row < self.lines.len() && self.is_blank(row) {
            row += 1;
        }
        row
    }

    /// Indents line `row` to `column`, spaces only: the columns are what is compared.
    fn set(&mut self, row: usize, column: usize) {
        let line = &self.lines[row];
        let text = line.trim_start_matches([' ', '\t']);
        if indentation(line) != column || line.len() - text.len() != column {
            let new = format!("{}{text}", " ".repeat(column));
            if new != self.lines[row] {
                self.lines[row] = new;
                self.dirty = true;
            }
        }
    }

    /// Indents the lines with text from `from` to before `to` to `column`.
    fn indent_to(&mut self, column: usize, from: usize, to: usize) -> usize {
        let to = to.min(self.lines.len());
        for row in from..to {
            if !self.is_blank(row) {
                self.set(row, column);
            }
        }
        to.max(from)
    }

    /// Moves the lines from `from` to before `to` by `offset` columns, never past 0: a line
    /// with only blanks loses them, as Emacs's `indent-rigidly` does.
    fn shift(&mut self, from: usize, to: usize, offset: isize) {
        for row in from..to.min(self.lines.len()) {
            if self.is_blank(row) {
                if !self.lines[row].is_empty() {
                    self.lines[row].clear();
                    self.dirty = true;
                }
                continue;
            }
            let column = indentation(&self.lines[row]).cast_signed() + offset;
            self.set(row, column.max(0).cast_unsigned());
        }
    }

    /// `org-indent-region` from row `from` to before row `to`: from the first line with text.
    fn indent_region(&mut self, from: usize, to: usize, budget: &mut Budget) -> Option<()> {
        let row = self.skip_blank(from, to);
        self.indent_rows(row, to, budget)
    }

    /// The elements from row `from` to before row `to`, each in turn.
    fn indent_rows(&mut self, from: usize, to: usize, budget: &mut Budget) -> Option<()> {
        let mut row = from;
        while row < to && row < self.lines.len() {
            if is_heading_line(&self.lines[row]) {
                row += 1;
                continue;
            }
            self.refresh(budget)?;
            let start = self.rope.line_start(row);
            let Some(element) = self
                .section
                .at(start)
                .last()
                .map(|element| (*element).clone())
            else {
                row += 1;
                continue;
            };
            let column = Rule {
                section: &self.section,
            }
            .expected(Some(&element), false, start);
            let end = self.row_of(element.end).max(row + 1);
            row = match element.kind {
                Kind::ExportBlock | Kind::ExampleBlock => {
                    let offset = column.cast_signed() - indentation(&self.lines[row]).cast_signed();
                    if offset != 0 {
                        let begin = self.row_of(element.begin);
                        self.shift(begin, end, offset);
                    }
                    end
                }
                kind if matches!(kind, Kind::Paragraph | Kind::Table | Kind::TableRow)
                    || (element.contents.is_none() && kind != Kind::SrcBlock) =>
                {
                    self.indent_to(column, row, end.min(to))
                }
                kind => self.three_parts(kind, &element, column, row, end, to, budget)?,
            };
        }
        Some(())
    }

    /// An element with a first part, contents and a last part, at row `row`, ending before
    /// row `end`, in a region that ends before row `to`: where the next element starts.
    #[expect(
        clippy::too_many_arguments,
        reason = "the element's rows and the region's, which the steps share"
    )]
    fn three_parts(
        &mut self,
        kind: Kind,
        element: &crate::org::element::Element,
        column: usize,
        row: usize,
        end: usize,
        to: usize,
        budget: &mut Budget,
    ) -> Option<usize> {
        let post = self.row_of(element.post_affiliated);
        let contents_begin = match (&element.contents, kind) {
            (_, Kind::FootnoteDefinition | Kind::Item | Kind::PlainList) => {
                self.skip_blank(post + 1, self.lines.len())
            }
            (Some(contents), _) => self.row_of(contents.start),
            (None, _) => post + 1,
        };
        let contents_end = match &element.contents {
            Some(contents) if !is_lesser_block(kind) || kind == Kind::VerseBlock => {
                self.row_of(contents.end)
            }
            _ => {
                // A src block's closing line: its last line with text.
                let mut last = end.saturating_sub(1);
                while last > post && self.is_blank(last) {
                    last -= 1;
                }
                last
            }
        };
        let mut row = match kind {
            Kind::PlainList => {
                let offset = column.cast_signed() - indentation(&self.lines[row]).cast_signed();
                if offset != 0 {
                    let begin = self.row_of(element.begin);
                    self.shift(begin, end, offset);
                }
                contents_begin
            }
            Kind::Item => contents_begin,
            _ => self.indent_to(column, row, contents_begin.min(to)),
        };
        if row < to && !matches!(kind, Kind::ExampleBlock | Kind::VerseBlock | Kind::SrcBlock) {
            self.indent_region(row, contents_end.min(to), budget)?;
        }
        row = contents_end.min(to);
        if row < to {
            row = self.indent_to(column, row, end.min(to));
        }
        Some(row)
    }
}
