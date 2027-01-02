//! Indentation at every cursor of the selected window (ADR 0115): `TAB` reindenting the
//! cursors' lines, and the line a typed closer starts; each mode's indentation, which a buffer
//! takes when it takes the mode; and what the commands in the modules below share: `RET`
//! (`newline`), the region's commands (`region`), a line's (`line`) and Markdown's
//! (`markdown`), over lines read in one pass (`leads`); and each mode's closing words, which
//! `RET` reindents the line it leaves for (ADR 0215); Ruby's `end` that `RET` adds after a line
//! that opens a block (`endwise`, ADR 0217); and a save's reindent (`on_save`, ADR 0216). The
//! rules are the buffer's mode's, in `indent`; these apply their answers as one edit. The comment
//! commands (`comment`, ADR 0224) live here too: they change a region's lines at its least
//! indentation, read by `leads` within the region commands' bounds. So does aligning a
//! Markdown table (`table`, ADR 0286), which lays out the blanks between its pipes. Python's
//! `TAB`, its `DEL` in a line's indentation and the clauses `RET` places are `python`'s (ADR 0347);
//! what keeps the TAB of a Makefile's recipe lines is `makefile`'s (ADR 0349). Squeezing the blanks and the blank lines
//! around the cursors is `blanks`'; and what makes a literate file's lines start behind their `>` is `literate`'s (ADR
//! 0375).
//!
//! Must not depend on: `command` or `keymap`; the commands call this.
//!
//! The text around a cursor is read a little at a time, at most [`SCAN`] bytes, so that a
//! line of a gigabyte of spaces costs no more than a short one.

use std::fmt;
use std::ops::Range;

use super::Editor;
use crate::buffer::{Buffer, EditError, Mode, Replacement};
use crate::indent::{self, Answer, Budget, Line, MAX_COLUMN, Settings, Style};
use crate::rope::Rope;
use crate::selection::OffsetEdit;
use crate::sum_tree::Bias;

/// The most bytes read before or after a cursor for the spaces and tabs around it, or at a
/// line's start for its indentation. Past them, the rules answer no column (`indent`'s own
/// bound on what it reads at a line's start is the same).
const SCAN: usize = 4096;

mod blanks;
mod by_hand;
mod comment;
mod endwise;
mod from_text;
mod justfile;
mod leads;
mod line;
mod literate;
mod makefile;
mod markdown;
mod newline;
mod on_save;
mod opener;
mod org_src;
mod python;
mod region;
mod settings;
mod table;
mod yaml;

pub(super) use settings::Indents;
#[cfg(test)]
pub(in crate::editor) use settings::compiled_modes;

pub use by_hand::{IndentByHand, IndentNotSet};
pub use comment::{CommentAct, CommentError};
pub use from_text::{IndentJob, IndentRead};
use literate::margin;
pub(super) use makefile::keeps_recipe_tabs;
use newline::spots;
pub(super) use org_src::src_mode;
pub use region::Shift;
pub use table::TableError;

/// What the commands here keep from one key to the next.
#[derive(Clone, Debug, Default)]
pub(super) struct KeyRuns {
    /// The layer of `C-x TAB`, while it is open.
    pub(super) rigid: Option<region::RigidLayer>,
    /// Where a `cycle-spacing` stands.
    spacing: Option<blanks::SpacingCycle>,
}

/// Why an indentation command changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentError {
    /// A cursor has no mark, so no region.
    NoMark,
    /// The regions hold more than one command may reindent on the UI thread.
    TooLarge,
    /// The buffer's mode has no rules to reindent lines by.
    NoRules,
    /// The cursor is in no Markdown list item.
    NotInList,
    /// More text would go in than one command may insert.
    TooMuchText,
    /// More blanks are around a cursor than one command reads.
    TooManyBlanks,
    /// The edit failed.
    Edit(EditError),
}

impl fmt::Display for IndentError {
    /// The message Emacs shows, where it has one.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMark => f.write_str("The mark is not set now"),
            Self::TooLarge => f.write_str("Region too large to indent"),
            Self::NoRules => f.write_str("No indentation rules in this mode"),
            Self::NotInList => f.write_str("Not in a list"),
            Self::TooMuchText => f.write_str("Too much text to insert"),
            Self::TooManyBlanks => f.write_str("Too many blanks for one command"),
            Self::Edit(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for IndentError {}

impl From<EditError> for IndentError {
    fn from(error: EditError) -> Self {
        Self::Edit(error)
    }
}

/// The rules of a mode, as `Mode::indent_rules` gives them.
type Rules = fn(&Rope, Settings, &[Line], &mut Budget) -> Vec<Answer>;

/// The rules `TAB`, `indent-region` and a typed closer reindent a buffer's lines by, in a
/// buffer of the person's: Rust's and TOML's, those of ADR 0164's languages of brackets and
/// tags, Ruby's, C's, C++'s and Bash's (ADR 0215), Dart's (ADR 0343), Swift's (ADR 0346),
/// PHP's (ADR 0366), Vue's (ADR 0367), Blade's (ADR 0372), Java's (ADR 0356), Kotlin's (ADR 0359), Groovy's (ADR 0363),
/// Objective-C's (ADR 0364), XML's (ADR 0362),
/// OCaml's, dune's and opam's (ADR 0378), SQL's (ADR 0348), Dockerfiles' and Justfiles' (ADR 0349), and Python's, which move only lines that go on with a statement (ADR 0347). Markdown's, YAML's and
/// Python's `TAB` cycle through their stops instead, and Fundamental mode keeps the tab stops.
fn reindenting(buffer: &Buffer) -> Option<Rules> {
    let language = matches!(
        buffer.mode(),
        Mode::Rust
            | Mode::Toml
            | Mode::Css
            | Mode::Scss
            | Mode::Terraform
            | Mode::Graphql
            | Mode::Perl
            | Mode::Latex
            | Mode::Json
            | Mode::Html
            | Mode::Vue
            | Mode::Php
            | Mode::Blade
            | Mode::Xml
            | Mode::JavaScript
            | Mode::TypeScript
            | Mode::Tsx
            | Mode::Go
            | Mode::Ruby
            | Mode::C
            | Mode::Cpp
            | Mode::Bash
            | Mode::Dart
            | Mode::Swift
            | Mode::Java
            | Mode::CSharp
            | Mode::Kotlin
            | Mode::Groovy
            | Mode::ObjectiveC
            | Mode::Python
            | Mode::Haskell
            | Mode::LiterateHaskell
            | Mode::Ocaml
            | Mode::Dune
            | Mode::Opam
            | Mode::Sql
            | Mode::Dockerfile
            | Mode::Just
    ) && !buffer.is_internal();
    buffer.mode().indent_rules().filter(|_| language)
}

/// Org's rules, for `TAB` in an Org buffer of the person's (ADR 0228): `org-indent-line`'s
/// column. Not [`reindenting`]'s, as Org neither reindents a typed closer's line nor a saved
/// buffer, and `indent-region` takes its own pass ([`crate::indent::org_region`]).
fn org_rules(buffer: &Buffer) -> Option<Rules> {
    (buffer.mode() == Mode::Org && !buffer.is_internal()).then_some(indent::org as Rules)
}

/// What tells, in a buffer in `mode`, a line that `RET` reindents as it leaves it: in Ruby, one
/// that starts with `end` or a middle word such as `else`, in Bash with `fi`, `done`, `esac`,
/// a middle word such as `then` or `;;` (ADR 0215), as Emacs's `electric-indent-mode`
/// reindents it; in Python with `else`, `case` or their kin (ADR 0347); in SQL
/// with a clause's word such as `FROM`, or a block's (ADR 0348);
/// in OCaml with `|`, `end`, `in` or their kin (ADR 0378);
/// in Blade with an `@endif`, an `@else` or their kin (ADR 0372);
/// in LaTeX with an `\end{` (ADR 0389).
fn closing_words(mode: Mode) -> Option<fn(&[u8]) -> bool> {
    match mode {
        Mode::Ruby => Some(indent::ruby_starts_with_closing_word),
        Mode::Bash => Some(indent::bash_starts_with_closing_word),
        Mode::Python => Some(indent::python_may_start_with_clause),
        Mode::Sql => Some(indent::sql_starts_with_closing_word),
        Mode::Ocaml => Some(indent::ocaml_starts_with_closing_word),
        Mode::Blade => Some(indent::blade_starts_with_closing_word),
        Mode::Latex => Some(indent::latex_starts_with_end),
        _ => None,
    }
}

/// Whether a buffer in `mode` has elements whose end tag a typed `</` reindents: HTML, XML, and
/// JavaScript's and TSX's JSX.
fn has_tags(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::Html | Mode::Vue | Mode::Blade | Mode::Xml | Mode::JavaScript | Mode::Tsx
    )
}

impl Editor {
    /// Whether `RET` indents the line it starts (`electric-indent-mode`, ADR 0115): on by
    /// default.
    pub fn electric_indent(&self) -> bool {
        self.electric_indent
    }

    /// Turns `RET`'s indentation and the typed closers' on or off.
    pub fn set_electric_indent(&mut self, on: bool) {
        self.electric_indent = on;
    }

    /// `TAB` (`indent-for-tab-command`): in a mode [`reindenting`] names, reindents the line of
    /// every cursor of the selected window, each once, as one edit; on a line reindented, a
    /// cursor inside the indentation goes to its end, and one in the text keeps its place in
    /// it. A line already right does not change. In Org, by `org-indent-line`'s rule (ADR 0228),
    /// which Org's `TAB` runs where it neither cycles nor moves anything. In Markdown it cycles each line through the
    /// columns its list gives it, and in YAML, Python and Haskell through the levels the lines before allow. In a
    /// Makefile it gives a recipe line the TAB it lacks, and in a Justfile a line its recipe's
    /// indentation (ADR 0349). In
    /// Fundamental mode and internal buffers it runs [`Editor::tab_to_tab_stop`], and in CSV mode, where that puts a tab if one parts the fields (ADR 0384).
    pub fn indent_for_tab(&mut self) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        if self.in_literate_prose() {
            return self.tab_to_tab_stop();
        }
        if let Some(places) = python::places_of(buffer) {
            return self.tab_through(places);
        }
        if keeps_recipe_tabs(buffer) {
            return self.makefile_tab();
        }
        if justfile::is_justfile(buffer) {
            return self.justfile_tab();
        }
        let Some(rules) = reindenting(buffer).or_else(|| org_rules(buffer)) else {
            if buffer.mode() == Mode::Markdown && !buffer.is_internal() {
                return self.markdown_tab();
            }
            if buffer.mode() == Mode::Yaml && !buffer.is_internal() {
                return self.yaml_tab();
            }
            return self.tab_to_tab_stop();
        };
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason));
        }
        let rope = buffer.text();
        let mut rows: Vec<usize> = window
            .selections
            .iter()
            .map(|selection| rope.offset_to_point(selection.cursor).row)
            .collect();
        rows.dedup();
        // In Org, src code lines are indented by their language's rules, after the others
        // (ADR 0242).
        let mut budget = Budget::new();
        let src = self.src_code_rows(&rows, &mut budget);
        rows.retain(|row| src.binary_search(row).is_err());
        let mut answered = self.reindent_rows(rules, &rows, &mut budget)?;
        self.tab_src_rows(&src, &mut budget)?;
        answered.extend(src);
        answered.sort_unstable();
        // A cursor inside the indentation of a line answered goes to the end of it; one in a
        // string the rules keep stays where it is.
        self.cursors_past_indentation(&answered);
        Ok(())
    }

    /// The column the line of `offset` in the selected window's buffer is indented to, the buffer's
    /// indentation settings, and whether [`Editor::indent_blank_lines`] indents its lines.
    pub(in crate::editor) fn indentation_at(&self, offset: usize) -> (usize, Settings, bool) {
        let buffer = self.current().1;
        let rope = buffer.text();
        let start = margin(buffer.mode(), rope, rope.offset_to_point(offset).row);
        let settings = buffer.indent_settings();
        let column = leading(rope, start, settings.tab_width()).1;
        let later = reindenting(buffer).is_some() && self.electric_indent;
        (column.min(indent::MAX_COLUMN), settings, later)
    }

    /// The columns [`Editor::indent_blank_lines`] would give the empty lines at `offsets`, ascending, of the
    /// selected window's buffer, with their offsets: none where it gives none.
    pub(in crate::editor) fn blank_line_columns(&self, offsets: &[usize]) -> Vec<(usize, usize)> {
        let buffer = self.current().1;
        let Some(rules) = reindenting(buffer).filter(|_| self.electric_indent) else {
            return Vec::new();
        };
        if offsets.is_empty() {
            return Vec::new();
        }
        let rope = buffer.text();
        let lines: Vec<_> = (offsets.iter())
            .map(|&at| Line::Row(rope.offset_to_point(at).row))
            .collect();
        let answers = rules(rope, buffer.indent_settings(), &lines, &mut Budget::new());
        (offsets.iter().zip(answers))
            .filter_map(|(&at, answer)| match answer {
                Answer::Column(column) => Some((at, column)),
                Answer::Keep => None,
            })
            .collect()
    }

    /// Indents each blank line a cursor of the selected window is at the end of by its mode's
    /// rules, as a typed line break would, and leaves the cursor at its end; not in a mode
    /// [`reindenting`] leaves out, nor with `electric-indent-mode` off. A line that does not start in the
    /// one of `within`, ascending and apart, that its cursor is in is left as it is. Returns what it
    /// changed.
    pub(in crate::editor) fn indent_blank_lines(
        &mut self,
        within: &[Range<usize>],
    ) -> Vec<OffsetEdit> {
        let (window, buffer) = self.current();
        let Some(rules) = reindenting(buffer).filter(|_| self.electric_indent) else {
            return Vec::new();
        };
        let rope = buffer.text();
        let tabs = buffer.tab_width();
        let blank = |at: usize| {
            let row = rope.offset_to_point(at).row;
            let start = margin(buffer.mode(), rope, row);
            let ends = at == rope.len() || rope.byte_at(at) == Some(b'\n');
            let from = within
                .partition_point(|range| range.start <= start)
                .checked_sub(1);
            let inside = from.is_some_and(|index| at <= within[index].end);
            let len = leading(rope, start, tabs).0;
            (ends && inside && start + len == at).then_some((row, start, len))
        };
        let lines: Vec<(usize, usize, usize)> = (window.selections.iter())
            .filter_map(|selection| blank(selection.cursor))
            .collect();
        if lines.is_empty() {
            return Vec::new();
        }
        let rows: Vec<usize> = lines.iter().map(|&(row, ..)| row).collect();
        // A buffer that takes no edit keeps its lines.
        let done = self.reindent_rows(rules, &rows, &mut Budget::new());
        self.cursors_past_indentation(&rows);
        if done.is_err() {
            return Vec::new();
        }
        let buffer = self.current().1;
        let rope = buffer.text();
        let edits = lines.into_iter().map(|(row, start, old_len)| OffsetEdit {
            start,
            old_len,
            new_len: leading(rope, margin(buffer.mode(), rope, row), tabs).0,
        });
        edits.filter(|edit| edit.new_len != edit.old_len).collect()
    }

    /// Moves each cursor of the selected window on one of `rows`, ascending, that is inside its
    /// line's indentation to the end of it.
    fn cursors_past_indentation(&mut self, rows: &[usize]) {
        let (window, buffer) = self.current_mut();
        let rope = buffer.text();
        let mode = buffer.mode();
        window.selections.update(|selection| {
            let row = rope.offset_to_point(selection.cursor).row;
            if rows.binary_search(&row).is_ok() {
                let start = margin(mode, rope, row);
                let end = start + leading(rope, start, buffer.tab_width()).0;
                selection.cursor = selection.cursor.max(end);
            }
            Ok::<(), ()>(())
        });
    }

    /// After a typed `}`, `)` or `]` (electric closers, ADR 0115): with
    /// `electric-indent-mode` on, in a mode [`reindenting`] names, reindents each cursor's line
    /// whose first non-blank is the closer just before the cursor, so the closer lands under its
    /// opener's line; in HTML, XML and JSX, the `/` of a `</` that starts the line too, so an end tag
    /// lands under its element's line (ADR 0164). The typing command calls it, so the change
    /// undoes with the typing.
    pub fn indent_typed_closers(&mut self) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        let Some(rules) = reindenting(buffer).filter(|_| self.electric_indent) else {
            return Ok(());
        };
        let rope = buffer.text();
        let tags = has_tags(buffer.mode());
        let mut rows: Vec<usize> = window
            .selections
            .iter()
            .filter_map(|selection| {
                let at = selection.cursor;
                let closer = rope.byte_at(at.checked_sub(1)?)?;
                let row = rope.offset_to_point(at).row;
                let start = margin(buffer.mode(), rope, row);
                // Where the closer starts: a `</`'s `<`.
                let from = match closer {
                    b'}' | b')' | b']' => at - 1,
                    b'/' if tags && at >= 2 && rope.byte_at(at - 2) == Some(b'<') => at - 2,
                    _ => return None,
                };
                let first = from >= start && blanks_before(rope, from, start) == from - start;
                first.then_some(row)
            })
            .collect();
        rows.dedup();
        if rows.is_empty() {
            return Ok(());
        }
        self.reindent_rows(rules, &rows, &mut Budget::new())
            .map(|_| ())
    }

    /// Reindents `rows` by `rules`, as one edit: each line answered a column it does not
    /// have gets that indentation, in the buffer's style. Returns the rows answered a column,
    /// in order. The rules read within `budget`, which a command's passes share.
    fn reindent_rows(
        &mut self,
        rules: Rules,
        rows: &[usize],
        budget: &mut Budget,
    ) -> Result<Vec<usize>, EditError> {
        let buffer = self.current().1;
        let lines: Vec<_> = rows.iter().map(|&row| Line::Row(row)).collect();
        let answers = rules(buffer.text(), buffer.indent_settings(), &lines, budget);
        let columns: Vec<(usize, usize)> = rows
            .iter()
            .zip(answers)
            .filter_map(|(&row, answer)| match answer {
                Answer::Column(column) => Some((row, column)),
                Answer::Keep => None,
            })
            .collect();
        self.set_columns(&columns)?;
        Ok(columns.into_iter().map(|(row, _)| row).collect())
    }

    /// Indents each of `columns`' rows, ascending, to its column in the buffer's style, as
    /// one edit; a line already so indented is not touched.
    fn set_columns(&mut self, columns: &[(usize, usize)]) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        let id = window.buffer();
        let rope = buffer.text();
        let settings = buffer.indent_settings();
        let mut texts = Vec::new();
        let mut ranges = Vec::new();
        for &(row, column) in columns {
            let start = margin(buffer.mode(), rope, row);
            let (bytes, now) = leading(rope, start, settings.tab_width());
            if has_indentation(rope, start..start + bytes, now, column, settings) {
                continue;
            }
            texts.push(settings.indentation(column));
            ranges.push(start..start + bytes);
        }
        if !texts.is_empty() {
            let edits: Vec<_> = ranges
                .into_iter()
                .zip(&texts)
                .map(|(range, text)| Replacement { range, text })
                .collect();
            self.apply_edits(id, &edits)?;
        }
        Ok(())
    }
}

/// Whether the indentation in `range`, which reaches `now`, already is the one that reaches
/// `column` in `settings`' style. Spaces, or tabs then spaces, are as long as what they reach
/// says: only an indentation that reaches the column in as many bytes is read to compare.
fn has_indentation(
    rope: &Rope,
    range: Range<usize>,
    now: usize,
    column: usize,
    settings: Settings,
) -> bool {
    now == column
        && range.len() == indentation_bytes(settings, column)
        && text_of(rope, range) == settings.indentation(column)
}

/// The length in bytes of the indentation that reaches `column` in `settings`' style.
fn indentation_bytes(settings: Settings, column: usize) -> usize {
    match settings.style() {
        Style::Spaces => column,
        Style::Tabs => {
            let width = settings.tab_width().get() as usize;
            column / width + column % width
        }
    }
}

/// The spaces and tabs just before `at`, back to `start` at most, in bytes, reading at most
/// [`SCAN`] of them, a little first: most cursors follow text.
fn blanks_before(rope: &Rope, at: usize, start: usize) -> usize {
    let blank = |byte| matches!(byte, b' ' | b'\t');
    let follows_blank = at
        .checked_sub(1)
        .and_then(|before| rope.byte_at(before))
        .is_some_and(blank);
    if at <= start || !follows_blank {
        return 0;
    }
    let mut back = 64;
    loop {
        let from = rope.clip_offset(at.saturating_sub(back).max(start), Bias::Left);
        let text = text_of(rope, from..at);
        let blanks = text.bytes().rev().take_while(|&byte| blank(byte)).count();
        if blanks < text.len() || from == start || back >= SCAN {
            return blanks;
        }
        back = (back * 8).min(SCAN);
    }
}

/// The indentation of the line that starts at `start`, reading at most [`SCAN`] bytes: its
/// length in bytes and the column it reaches, as the rules count it.
fn leading(rope: &Rope, start: usize, tab_width: crate::display_map::TabWidth) -> (usize, usize) {
    let to = rope.clip_offset((start + SCAN).min(rope.len()), Bias::Left);
    indent::indentation(rope.chunks_in_range(start..to), tab_width)
}

/// The text in `range`, copied.
fn text_of(rope: &Rope, range: Range<usize>) -> String {
    rope.chunks_in_range(range).collect()
}

#[cfg(test)]
mod bash_tests;
#[cfg(test)]
mod blade_tests;
#[cfg(test)]
mod c_tests;
#[cfg(test)]
mod csharp_tests;
#[cfg(test)]
mod dart_tests;
#[cfg(test)]
mod dockerfile_tests;
#[cfg(test)]
mod groovy_tests;
#[cfg(test)]
mod haskell_tests;
#[cfg(test)]
mod java_tests;
#[cfg(test)]
mod kotlin_tests;
#[cfg(test)]
mod languages_tests;
#[cfg(test)]
mod latex_tests;
#[cfg(test)]
mod objc_tests;
#[cfg(test)]
mod ocaml_tests;
#[cfg(test)]
mod open_line_tests;
#[cfg(test)]
mod perl_tests;
#[cfg(test)]
mod php_tests;
#[cfg(test)]
mod ruby_tests;
#[cfg(test)]
mod sql_tests;
#[cfg(test)]
mod swift_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vue_tests;
#[cfg(test)]
mod xml_tests;
