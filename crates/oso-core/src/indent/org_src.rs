//! Org's native indentation of a src block's code (ADR 0242): what Org 9.8's `TAB` does to a
//! code line when `org-src-tab-acts-natively` is on, as it is by default, and `RET` to the line
//! it starts there. The code is indented by its language's rules, which the caller gives.
//!
//! Must not depend on: `buffer`, `editor` or anything that runs; it reads the section around a
//! line from the rope, and the code as text.
//!
//! - Written from Org's behaviour and checked against what `emacs -Q --batch` did on generated
//!   documents (`org_src/corpus.txt`, made by `org_src/corpus.el`), with a toy language whose
//!   rule the tests give too; no Org Lisp is copied.
//! - A code line is one strictly between a src block's `#+begin_src` line and its closing line.
//!   The block's base is the indentation of its first line, its first affiliated keyword's if
//!   it has any, plus `org-src-content-indentation`; with the `-i` switch it has none.
//! - With a base, the line first goes to it, in the Org buffer's style. The code is then read
//!   as a buffer of its own: without the indentation all its lines with text share, unless one
//!   of them has none, a blank line with less than that losing its blanks. The line is indented
//!   there by the language's rules, in the language's style, and every line that is not empty
//!   gets the base back in front, in the Org buffer's style. A line left empty then goes to the
//!   base. So one `TAB` may move every line of the block.
//! - Only the blanks a line starts with change. Org's escaping commas stay; the rules read the
//!   lines without them, as Org's edit buffer has them.
//! - Org's columns count a tab to the next multiple of 8; the language's, its tab width.

use std::ops::Range;

use super::{Answer, Budget, LINE_COST, Line, Settings, Style};
use crate::org::element::{Element, Kind, Section, bounds};
use crate::rope::Rope;

/// The width of a tab in Org's columns: Org's `tab-width` is always 8.
const ORG_TAB: usize = 8;

/// A src block's code line, as `TAB` finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeLine {
    /// The code's bytes: from the line after `#+begin_src` to the closing line's start.
    pub(crate) code: Range<usize>,
    /// The line's index among the code's lines.
    pub(crate) row: usize,
    /// The indentation of the block's first line, its first affiliated keyword's if any.
    pub(crate) first: usize,
    /// The language word, as written.
    pub(crate) language: Option<String>,
    /// Whether the block keeps its code's indentation (`-i`): no base comes or goes.
    pub(crate) preserve: bool,
    /// Whether the block is in a list item, where Org's `RET` indents the new line before the
    /// text after the cursor comes back to it.
    pub(crate) in_item: bool,
}

impl CodeLine {
    /// The base of the block's code with `content` columns of content indentation, `None`
    /// with `-i`.
    pub(crate) fn base(&self, content: usize) -> Option<usize> {
        (!self.preserve).then_some(self.first + content)
    }
}

/// The code line that starts at `start`, if it is one: Org's native `TAB` indents it. Reads
/// the section around it, within `budget`, and `None` past it.
pub(crate) fn code_line(rope: &Rope, start: usize, budget: &mut Budget) -> Option<CodeLine> {
    let range = bounds(rope, start);
    if !budget.spend(range.len() + LINE_COST) {
        return None;
    }
    let section = Section::read(rope, range);
    let path = section.at(start);
    let in_item = path.iter().any(|element| element.kind == Kind::Item);
    let element = *path.last()?;
    if element.kind != Kind::SrcBlock || start <= element.post_affiliated {
        return None;
    }
    let mut line = block(&section, element, in_item);
    if start >= line.code.end {
        return None;
    }
    let mut at = line.code.start;
    while at < start {
        at = section.next_line(at);
        line.row += 1;
    }
    Some(line)
}

/// Src block `element` of `section`, as a [`CodeLine`] at its first code line.
fn block(section: &Section, element: &Element, in_item: bool) -> CodeLine {
    let closing = super::org::closing_line(section, element);
    let (language, preserve) = header(section.line(element.post_affiliated));
    CodeLine {
        code: section.next_line(element.post_affiliated)..closing,
        row: 0,
        first: columns(
            leading(section.line(section.line_start(element.begin))),
            ORG_TAB,
        ),
        language,
        preserve,
        in_item,
    }
}

/// The src blocks whose code Org's `C-M-\` over rows `rows` of `rope` indents natively, in
/// order: those it reaches from the first of the rows with text, a block whose code starts
/// before the rows end, or that they start in. `None` past the budget.
pub(crate) fn region_blocks(
    rope: &Rope,
    rows: Range<usize>,
    budget: &mut Budget,
) -> Option<Vec<CodeLine>> {
    let end = rows.end.min(rope.line_count());
    let mut row = rows.start;
    let blank = |row: usize| {
        let range = rope.line_start(row)..rope.line_end(row);
        rope.chunks_in_range(range).all(|text| {
            text.bytes()
                .all(|byte| matches!(byte, b' ' | b'\t' | b'\r'))
        })
    };
    while row < end && blank(row) {
        row += 1;
    }
    let mut blocks = Vec::new();
    let mut section: Option<Section> = None;
    while row < end {
        let start = rope.line_start(row);
        // The empty line after the text's last line break holds nothing.
        if start == rope.len() {
            break;
        }
        if !section
            .as_ref()
            .is_some_and(|section| section.range().contains(&start))
        {
            let range = bounds(rope, start);
            if !budget.spend(range.len() + LINE_COST) {
                return None;
            }
            section = Some(Section::read(rope, range));
        }
        let Some(section) = section.as_ref() else {
            break;
        };
        let path = section.at(start);
        let Some(&element) = path.last().filter(|element| element.kind == Kind::SrcBlock) else {
            row += 1;
            continue;
        };
        let in_item = path.iter().any(|element| element.kind == Kind::Item);
        let found = block(section, element, in_item);
        if rope.offset_to_point(found.code.start).row < end {
            blocks.push(found);
        }
        // On past the block's blank lines after it, which are its own.
        row = (row + 1).max(rope.offset_to_point(element.end.min(rope.len())).row);
    }
    Some(blocks)
}

/// The language word of a `#+begin_src` line and whether its switches hold `-i`. Org reads
/// the word after one or more spaces, then a run of switches, each after spaces: `-i`, `-k`,
/// `-r`, `-l` with a quoted format, or `-n` or `+n` with an optional number.
fn header(line: &str) -> (Option<String>, bool) {
    let rest = line.trim_start_matches([' ', '\t']);
    let rest = rest.get("#+begin_src".len()..).unwrap_or("");
    let after = rest.trim_start_matches(' ');
    if after.len() == rest.len() || after.is_empty() || after.starts_with(char::is_whitespace) {
        return (None, false);
    }
    let end = after.find(char::is_whitespace).unwrap_or(after.len());
    let language = after[..end].to_owned();
    let mut switches = &after[end..];
    let mut preserve = false;
    loop {
        let next = switches.trim_start_matches(' ');
        if next.len() == switches.len() {
            break;
        }
        let taken = if let Some(format) = next.strip_prefix("-l \"") {
            // `-l`, a space, then a quoted format: up to the line's last quote.
            match format.rfind('"') {
                Some(close) if close > 0 => {
                    preserve |= holds_i(&format[..close]);
                    "-l \"".len() + close + 1
                }
                _ => break,
            }
        } else if let Some(word) = ["-i", "-k", "-r"]
            .iter()
            .find(|word| next.starts_with(*word))
        {
            preserve |= *word == "-i";
            2
        } else if next.starts_with("-n") || next.starts_with("+n") {
            let number = next[2..].trim_start_matches(' ');
            let digits = number.len()
                - number
                    .trim_start_matches(|c: char| c.is_ascii_digit())
                    .len();
            if digits > 0 {
                next.len() - number.len() + digits
            } else {
                2
            }
        } else {
            break;
        };
        switches = &next[taken..];
    }
    (Some(language), preserve)
}

/// Whether `text` holds `-i` with no word character after it.
fn holds_i(text: &str) -> bool {
    text.match_indices("-i").any(|(at, _)| {
        !text[at + 2..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric)
    })
}

/// How the code of a block is indented: its base, in what the Org buffer's indentation is made
/// of, and the language's setting.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Native {
    /// The base, `None` with `-i`.
    pub(crate) base: Option<usize>,
    /// What the Org buffer's indentation is made of.
    pub(crate) org: Style,
    /// The language's indentation setting.
    pub(crate) language: Settings,
}

/// One line of the code: the blanks it starts with, and what follows them.
struct CodeText<'a> {
    blanks: String,
    rest: &'a str,
}

impl CodeText<'_> {
    /// Whether nothing is on it: Emacs's end of line, a carriage return being part of the break.
    fn is_empty(&self) -> bool {
        self.blanks.is_empty() && matches!(self.rest, "" | "\r")
    }
}

impl Native {
    /// What `TAB` does to line `row` of `code`, the text of a block's code lines, each with its
    /// line break: the new blanks of each line that changes, by the range of its old ones in
    /// `code`. `indent` answers the column of a line of the code read as a buffer of its own,
    /// by its row.
    pub(crate) fn tab(
        self,
        code: &str,
        row: usize,
        indent: impl FnOnce(&Rope, usize) -> Answer,
    ) -> Vec<(Range<usize>, String)> {
        self.natively(code, row, indent, false)
    }

    /// What Org's `RET` in a list item does to line `row` of `code`, the new line, with text on
    /// it: [`Native::tab`] as if it were empty, the line's text then coming back after the
    /// blanks it was given, which go in at its start.
    pub(crate) fn tab_before(
        self,
        code: &str,
        row: usize,
        indent: impl FnOnce(&Rope, usize) -> Answer,
    ) -> Vec<(Range<usize>, String)> {
        self.natively(code, row, indent, true)
    }

    /// What `C-M-\\` does to the whole of `code`, the text of a block's code lines, each with
    /// its line break, as Org's `indent-region` in its edit buffer: without the indentation its
    /// lines share, every line but an empty one indented by `indent`, which answers the columns
    /// of the code read as a buffer of its own for the rows asked, then the base back in front.
    pub(crate) fn region(
        self,
        code: &str,
        indent: impl FnOnce(&Rope, &[Line]) -> Vec<Answer>,
    ) -> Vec<(Range<usize>, String)> {
        let mut lines = code_lines(code);
        let old: Vec<String> = lines.iter().map(|line| line.blanks.clone()).collect();
        if self.base.is_some() {
            remove_common(&mut lines, self.org);
        }
        let rows: Vec<Line> = (0..lines.len())
            .filter(|&row| !lines[row].is_empty())
            .map(Line::Row)
            .collect();
        let answers = indent(&edit_rope(&lines), &rows);
        let width = self.language.tab_width().get() as usize;
        for (row, answer) in rows.iter().zip(answers) {
            if let (Line::Row(row), Answer::Column(column)) = (*row, answer) {
                let style = self.language.style();
                lines[row].blanks = indent_line_to(&lines[row].blanks, column, style, width);
            }
        }
        self.write_back(&mut lines);
        changes(code, &lines, &old)
    }

    /// Puts the base back in front of every line that is not empty.
    fn write_back(self, lines: &mut [CodeText<'_>]) {
        let base = self.base.unwrap_or(0);
        if base > 0 {
            let front = indent_to(0, base, self.org, ORG_TAB);
            for line in lines.iter_mut().filter(|line| !line.is_empty()) {
                line.blanks.insert_str(0, &front);
            }
        }
    }

    fn natively(
        self,
        code: &str,
        row: usize,
        indent: impl FnOnce(&Rope, usize) -> Answer,
        held: bool,
    ) -> Vec<(Range<usize>, String)> {
        let mut lines = code_lines(code);
        if row >= lines.len() {
            return Vec::new();
        }
        if held {
            lines[row] = CodeText {
                blanks: String::new(),
                rest: "",
            };
        }
        let old: Vec<String> = lines.iter().map(|line| line.blanks.clone()).collect();
        if let Some(base) = self.base {
            lines[row].blanks = indent_line_to(&lines[row].blanks, base, self.org, ORG_TAB);
            remove_common(&mut lines, self.org);
        }
        if let Answer::Column(column) = indent(&edit_rope(&lines), row) {
            let width = self.language.tab_width().get() as usize;
            let style = self.language.style();
            lines[row].blanks = indent_line_to(&lines[row].blanks, column, style, width);
        }
        self.write_back(&mut lines);
        if let Some(base) = self.base
            && lines[row].is_empty()
        {
            lines[row].blanks = indent_to(0, base, self.org, ORG_TAB);
        }
        changes(code, &lines, &old)
    }
}

/// The lines of `code`, each with its line break.
fn code_lines(code: &str) -> Vec<CodeText<'_>> {
    code.split_inclusive('\n')
        .map(|line| {
            let line = line.strip_suffix('\n').unwrap_or(line);
            let rest = line.trim_start_matches([' ', '\t']);
            CodeText {
                blanks: line[..line.len() - rest.len()].to_owned(),
                rest,
            }
        })
        .collect()
}

/// The code as Org's edit buffer holds it: `lines`, their escaping commas gone.
fn edit_rope(lines: &[CodeText<'_>]) -> Rope {
    let edit: String = lines
        .iter()
        .map(|line| format!("{}{}\n", line.blanks, unescaped(line.rest)))
        .collect();
    Rope::from(edit.as_str())
}

/// The new blanks of each line of `code` whose `lines` changed from `old`, by the range of the
/// old ones in `code`.
fn changes(code: &str, lines: &[CodeText<'_>], old: &[String]) -> Vec<(Range<usize>, String)> {
    let mut changed = Vec::new();
    let mut start = 0;
    for ((line, old), text) in lines.iter().zip(old).zip(code.split_inclusive('\n')) {
        if line.blanks != *old {
            changed.push((start..start + old.len(), line.blanks.clone()));
        }
        start += text.len();
    }
    changed
}

/// `rest` as Org's edit buffer has it: a comma that escapes a `*` or `#+` at the line's start,
/// the last of the commas there, gone.
fn unescaped(rest: &str) -> std::borrow::Cow<'_, str> {
    let commas = rest.len() - rest.trim_start_matches(',').len();
    let after = &rest[commas..];
    if commas > 0 && (after.starts_with('*') || after.starts_with("#+")) {
        format!("{}{after}", &rest[..commas - 1]).into()
    } else {
        rest.into()
    }
}

/// Takes from every line the indentation all lines with text share, in Org's columns, as Org
/// readies its edit buffer: none if a line with text has none; a blank line with less loses
/// its blanks. A tab across the cut is split, as Emacs splits it in a buffer indented in
/// `style`. Org's search for the least starts from the edit buffer's end, so it never takes
/// more than the code's characters and one, and takes that many when no line has text.
fn remove_common(lines: &mut [CodeText<'_>], style: Style) {
    let end = 1 + lines
        .iter()
        .map(|line| line.blanks.chars().count() + unescaped(line.rest).chars().count() + 1)
        .sum::<usize>();
    let common = lines
        .iter()
        .filter(|line| !matches!(line.rest, "" | "\r"))
        .map(|line| columns(&line.blanks, ORG_TAB))
        .min()
        .map_or(end, |least| least.min(end));
    if common == 0 {
        return;
    }
    for line in lines {
        if columns(&line.blanks, ORG_TAB) < common {
            line.blanks.clear();
        } else {
            line.blanks = cut_front(&line.blanks, common, style, ORG_TAB);
        }
    }
}

/// The blanks `text` starts with.
fn leading(text: &str) -> &str {
    &text[..text.len() - text.trim_start_matches([' ', '\t']).len()]
}

/// The column `blanks` reach from column 0, a tab going to the next multiple of `width`.
fn columns(blanks: &str, width: usize) -> usize {
    blanks.chars().fold(0, |column, c| {
        if c == '\t' {
            (column / width + 1) * width
        } else {
            column + 1
        }
    })
}

/// What Emacs's `indent-to` inserts from column `from` to `to`: in [`Style::Tabs`] as many
/// tabs as fit, then spaces.
fn indent_to(from: usize, to: usize, style: Style, width: usize) -> String {
    let tabs = match style {
        Style::Tabs => (to / width).saturating_sub(from / width),
        Style::Spaces => 0,
    };
    if tabs > 0 {
        let mut text = "\t".repeat(tabs);
        text.push_str(&" ".repeat(to % width));
        text
    } else {
        " ".repeat(to.saturating_sub(from))
    }
}

/// The blanks before column `goal` of `blanks`, as Emacs's `move-to-column` with force leaves
/// them, and what is left after it: a tab across the column becomes spaces up to it, and the
/// rest of its width, a tab in [`Style::Tabs`] or spaces.
fn split_at_column(blanks: &str, goal: usize, style: Style, width: usize) -> (String, String) {
    let mut column = 0;
    for (at, c) in blanks.char_indices() {
        if column >= goal {
            return (blanks[..at].to_owned(), blanks[at..].to_owned());
        }
        let next = if c == '\t' {
            (column / width + 1) * width
        } else {
            column + 1
        };
        if next > goal {
            let before = format!("{}{}", &blanks[..at], " ".repeat(goal - column));
            let after = format!(
                "{}{}",
                indent_to(goal, next, style, width),
                &blanks[at + 1..]
            );
            return (before, after);
        }
        column = next;
    }
    let pad = indent_to(column, goal, style, width);
    (format!("{blanks}{pad}"), String::new())
}

/// `blanks` without their first `goal` columns.
fn cut_front(blanks: &str, goal: usize, style: Style, width: usize) -> String {
    split_at_column(blanks, goal, style, width).1
}

/// The blanks a line starting with `blanks` has after Emacs's `indent-line-to` column `goal`
/// in a buffer indented in `style` with tabs `width` wide: unchanged at it; to go right, its
/// last spaces go if a tab fits from the tab stop before, then `indent-to`; to go left, the
/// blanks are cut at the column.
fn indent_line_to(blanks: &str, goal: usize, style: Style, width: usize) -> String {
    let now = columns(blanks, width);
    if now == goal {
        return blanks.to_owned();
    }
    if now > goal {
        return split_at_column(blanks, goal, style, width).0;
    }
    let mut kept = blanks;
    if goal - now / width * width >= width {
        kept = kept.trim_end_matches(' ');
    }
    let from = columns(kept, width);
    format!("{kept}{}", indent_to(from, goal, style, width))
}

#[cfg(test)]
mod tests;
