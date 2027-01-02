//! Org's native indentation of src code (ADR 0242): `TAB` on a code line of an Org buffer of
//! the person's, and `RET` starting one, indent it by the block's language's rules, as Org's
//! `TAB` does with `org-src-tab-acts-natively` on; the transform is `indent::Native`'s. The
//! language word names a mode as the block's highlighting does (ADR 0228, step 4); a word that
//! names none is read in Fundamental mode, whose rule is Emacs's for it.
//!
//! Must not depend on: `command` or `keymap`; `TAB` and `RET` call this.
//!
//! - Each line is done in turn, from the first, on the text the one before left, as Org does
//!   one cursor's after another's: every one may move the whole block. All of it is one undo
//!   step, as one command's edits are.
//! - `RET`, as Org's, takes the blanks before the break away and then indents the new line;
//!   in a list item, a new line with text is indented as if empty, the text coming after.
//! - A Python line that starts a statement, and a Haskell line, goes to the deepest level it could have (ADR 0347, ADR 0375):
//!   it is put at the block's base first, so there is no cycle.
//! - `C-M-\` takes Org's own columns first, then indents the whole code of every block it
//!   reaches, as one edit after the other in one step.

use std::ops::Range;

use super::region::{Indentations, REGION_LIMIT};
use super::{Editor, IndentError, Rules};
use crate::buffer::{EditError, Mode, Replacement};
use crate::indent::{self, Answer, Budget, CodeLine, Line, Native, Style, code_line};
use crate::rope::Rope;

/// Org's `org-src-content-indentation`, unless `[org] src-content-indentation` says.
const ORG_SRC_CONTENT: usize = 2;

/// The mode a src block's language word names: the ones the block's highlighting knows, any
/// ASCII case, or Fundamental mode; a Markdown block's info string names one so too (ADR 0286).
pub(in crate::editor) fn src_mode(word: Option<&str>) -> Mode {
    let Some(word) = word else {
        return Mode::Fundamental;
    };
    match word.to_ascii_lowercase().as_str() {
        "emacs-lisp" | "elisp" => Mode::EmacsLisp,
        // Org opens all four in `sh-mode`.
        "sh" | "shell" | "bash" | "zsh" => Mode::Bash,
        "toml" => Mode::Toml,
        "json" => Mode::Json,
        "lua" => Mode::Lua,
        "dart" => Mode::Dart,
        "swift" => Mode::Swift,
        "python" | "py" | "python3" => Mode::Python,
        "haskell" | "hs" => Mode::Haskell,
        "cabal" => Mode::Cabal,
        "dune" => Mode::Dune,
        "opam" => Mode::Opam,
        "scss" => Mode::Scss,
        "terraform" | "hcl" | "tf" => Mode::Terraform,
        "graphql" | "gql" => Mode::Graphql,
        "perl" => Mode::Perl,
        "latex" | "tex" => Mode::Latex,
        "dockerfile" | "docker" | "containerfile" => Mode::Dockerfile,
        "make" | "makefile" => Mode::Makefile,
        "just" | "justfile" => Mode::Just,
        "java" => Mode::Java,
        "csharp" | "cs" => Mode::CSharp,
        "kotlin" => Mode::Kotlin,
        "groovy" | "gradle" | "jenkinsfile" => Mode::Groovy,
        "objc" | "objective-c" | "objectivec" | "obj-c" | "objc++" | "objcpp" | "objective-c++" => {
            Mode::ObjectiveC
        }
        "js" | "javascript" => Mode::JavaScript,
        "ts" | "typescript" => Mode::TypeScript,
        "tsx" => Mode::Tsx,
        "yaml" => Mode::Yaml,
        "html" => Mode::Html,
        "vue" => Mode::Vue,
        "css" => Mode::Css,
        "c" => Mode::C,
        "c++" | "cpp" => Mode::Cpp,
        "ruby" => Mode::Ruby,
        "rust" => Mode::Rust,
        "go" => Mode::Go,
        "sql" | "sqlite" | "postgresql" | "postgres" | "pgsql" | "psql" | "mysql" | "mariadb"
        | "plpgsql" => Mode::Sql,
        "xml" | "svg" | "plist" | "xsd" | "xsl" | "xslt" => Mode::Xml,
        "csv" | "tsv" => Mode::Csv,
        _ => Mode::Fundamental,
    }
}

impl Editor {
    /// Sets how many columns an Org src block's code is indented past the block's first line,
    /// as `org-src-content-indentation` (`[org] src-content-indentation`, ADR 0242). It applies
    /// from the next `TAB`.
    pub fn set_org_src_content_indentation(&mut self, columns: usize) {
        self.org_visibilities.looks.src_content = Some(columns);
    }

    /// Whether the selected buffer is an Org buffer of the person's, whose src code `TAB`
    /// indents natively.
    fn org_src_buffer(&self) -> bool {
        let buffer = self.current().1;
        buffer.mode() == Mode::Org && !buffer.is_internal()
    }

    /// Of `rows`, ascending, those that are src code lines of the selected Org buffer.
    pub(super) fn src_code_rows(&self, rows: &[usize], budget: &mut Budget) -> Vec<usize> {
        if !self.org_src_buffer() {
            return Vec::new();
        }
        let rope = self.current().1.text();
        rows.iter()
            .copied()
            .filter(|&row| code_line(rope, rope.line_start(row), budget).is_some())
            .collect()
    }

    /// `TAB` on each of `rows`, ascending src code lines, in turn.
    pub(super) fn tab_src_rows(
        &mut self,
        rows: &[usize],
        budget: &mut Budget,
    ) -> Result<(), EditError> {
        for &row in rows {
            self.indent_src_row(row, false, budget)?;
        }
        Ok(())
    }

    /// After `RET`'s breaks in an Org buffer, at each cursor of the selected window on a src
    /// code line, the line it left loses the blanks at its end and its own line is indented
    /// natively; one with text in a list item is indented as if empty, the cursor staying
    /// before its text.
    pub(super) fn indent_new_src_lines(&mut self, budget: &mut Budget) -> Result<(), EditError> {
        if !self.org_src_buffer() {
            return Ok(());
        }
        let (window, buffer) = self.current();
        let rope = buffer.text();
        let mut rows: Vec<usize> = window
            .selections
            .iter()
            .map(|selection| rope.offset_to_point(selection.cursor).row)
            .filter(|&row| row > 0)
            .collect();
        rows.dedup();
        let rows = self.src_code_rows(&rows, budget);
        let mut past = Vec::new();
        for row in rows {
            self.trim_line_end(row - 1)?;
            let rope = self.current().1.text();
            let start = rope.line_start(row);
            let held = rope
                .byte_at(start)
                .is_some_and(|byte| !matches!(byte, b'\n' | b'\r'));
            if !self.indent_src_row(row, held, budget)? {
                past.push(row);
            }
        }
        self.cursors_past_indentation(&past);
        Ok(())
    }

    /// Takes the spaces and tabs at the end of line `row` away.
    fn trim_line_end(&mut self, row: usize) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        let id = window.buffer();
        let rope = buffer.text();
        let start = rope.line_start(row);
        let end = rope.line_end(row);
        let blanks = super::blanks_before(rope, end, start);
        if blanks == 0 {
            return Ok(());
        }
        self.apply_edits(
            id,
            &[Replacement {
                range: end - blanks..end,
                text: "",
            }],
        )
    }

    /// How block `line`'s code is indented in a buffer indented in `org`'s style, and its
    /// language's rules.
    fn native_of(&self, line: &CodeLine, org: Style) -> (Native, Rules) {
        let mode = src_mode(line.language.as_deref());
        let native = Native {
            base: line.base((self.org_visibilities.looks.src_content).unwrap_or(ORG_SRC_CONTENT)),
            org,
            language: self.mode_indent(mode),
        };
        (native, mode.indent_rules().unwrap_or(indent::fundamental))
    }

    /// For `C-M-\` over `runs` of rows of the selected Org buffer, whose text is `rope`, with
    /// Org's own indentations `made`: the new blanks of each code line of the src blocks it
    /// reaches, as Org's `indent-region` leaves them, by their ranges in the text with `made`
    /// in it. None in another buffer.
    ///
    /// # Errors
    ///
    /// [`IndentError::TooLarge`] past `indent-region`'s budget.
    pub(super) fn src_region(
        &self,
        rope: &Rope,
        runs: &[Range<usize>],
        org: &Indentations,
    ) -> Result<Vec<(Range<usize>, String)>, IndentError> {
        if !self.org_src_buffer() {
            return Ok(Vec::new());
        }
        let mut made = rope.clone();
        for (range, text) in org.changes.iter().rev() {
            made.replace(range.clone(), &org.texts[text.clone()]);
        }
        let style = self.current().1.indent_settings().style();
        let mut budget = Budget::with_limit(REGION_LIMIT);
        let mut src = Vec::new();
        for run in runs {
            let blocks = indent::region_blocks(&made, run.clone(), &mut budget)
                .ok_or(IndentError::TooLarge)?;
            for block in blocks {
                let (native, rules) = self.native_of(&block, style);
                let code: String = made.chunks_in_range(block.code.clone()).collect();
                let settings = native.language;
                let changed = native.region(&code, |copy, lines| {
                    rules(copy, settings, lines, &mut budget)
                });
                let at = block.code.start;
                src.extend(
                    changed
                        .into_iter()
                        .map(|(range, blanks)| (at + range.start..at + range.end, blanks)),
                );
            }
        }
        if budget.is_spent() {
            return Err(IndentError::TooLarge);
        }
        Ok(src)
    }

    /// Indents src code line `row` natively; with `held`, as Org's `RET` in a list item does
    /// a new line with text. Returns whether it was so held: a line in no list item is not.
    fn indent_src_row(
        &mut self,
        row: usize,
        held: bool,
        budget: &mut Budget,
    ) -> Result<bool, EditError> {
        let (window, buffer) = self.current();
        let id = window.buffer();
        let rope = buffer.text();
        let Some(line) = code_line(rope, rope.line_start(row), budget) else {
            return Ok(false);
        };
        let CodeLine {
            code, row, in_item, ..
        } = &line;
        let (native, rules) = self.native_of(&line, buffer.indent_settings().style());
        let settings = native.language;
        let text: String = rope.chunks_in_range(code.clone()).collect();
        let places = super::python::places_in(src_mode(line.language.as_deref()));
        let column = |copy: &Rope, at: usize| {
            if let Some(places) = places
                && let Some(column) = super::python::deepest(places, copy, settings, at, budget)
            {
                return Answer::Column(column);
            }
            rules(copy, settings, &[Line::Row(at)], budget)
                .first()
                .copied()
                .unwrap_or(Answer::Keep)
        };
        let held = held && *in_item;
        let changes = if held {
            native.tab_before(&text, *row, column)
        } else {
            native.tab(&text, *row, column)
        };
        let edits: Vec<Replacement<'_>> = changes
            .iter()
            .map(|(range, blanks)| Replacement {
                range: code.start + range.start..code.start + range.end,
                text: blanks,
            })
            .collect();
        self.apply_edits(id, &edits)?;
        Ok(held)
    }
}

#[cfg(test)]
mod tests;
