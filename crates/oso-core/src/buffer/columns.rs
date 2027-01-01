//! How a buffer in CSV mode is read (ADR 0384): its separator, by hand, by its file's name or from how
//! its text starts, and whether its first row names the columns.
//!
//! Must not depend on: `window`, `editor` or `command`.

use std::path::Path;

use super::{Buffer, Mode};
use crate::csv::{Form, GUESS_BYTES, Place, Separator, guess};
use crate::sum_tree::Bias;

/// The largest text guessed again at an edit, while no separator is known: a table being typed.
const TYPED_BYTES: usize = 4 << 10;

/// What is known of a buffer's columns.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Columns {
    /// What `csv-set-separator` chose, none included.
    chosen: Option<Option<Separator>>,
    /// What its text's start says. None for a buffer that may hold secrets.
    guessed: Option<Separator>,
    /// The first row is one of the others, as `csv-toggle-header` says.
    no_header: bool,
}

impl Buffer {
    /// How its text is read in columns: none in another mode, in a buffer that may hold secrets, and
    /// while no separator is known.
    pub fn columns(&self) -> Option<Form> {
        if self.mode != Mode::Csv || self.is_secret() {
            return None;
        }
        Some(Form {
            separator: self.separator()?,
            header: !self.columns.no_header,
        })
    }

    /// What was chosen, else what its file's name says, else what was guessed.
    fn separator(&self) -> Option<Separator> {
        let Columns {
            chosen, guessed, ..
        } = self.columns;
        chosen.unwrap_or_else(|| self.named_tab().or(guessed))
    }

    /// Whether `TAB` puts a tab, as one parts its fields. In a buffer that may hold secrets too, where
    /// only its file's name and the person say so.
    pub(crate) fn tab_parts_fields(&self) -> bool {
        self.mode == Mode::Csv && self.separator() == Some(Separator::Tab)
    }

    /// Whether a `"` typed at `offset` opens a field, in CSV mode: only at its start, as elsewhere it is a
    /// character, such as an inch's or one of a quoted field. `read` is what was read for an offset before.
    /// Past [`GUESS_BYTES`] of text, a field is taken to start at its line; in one longer than that, none
    /// opens.
    pub(crate) fn quote_opens_field(&self, offset: usize, read: &mut (usize, Place)) -> bool {
        let line = self.text.line_start(self.text.offset_to_point(offset).row);
        let from = if offset > GUESS_BYTES { line } else { 0 };
        if read.0 < from || read.0 > offset {
            *read = (from, Place::Start);
        }
        if offset - read.0 > GUESS_BYTES {
            return false;
        }
        let separator = self.separator();
        for chunk in self.text.chunks_in_range(read.0..offset) {
            read.1 = read.1.past(chunk.as_bytes(), separator);
        }
        read.0 = offset;
        read.1 == Place::Start
    }

    /// Reads the text with `separator`, or as no table with none, until the buffer is killed. Returns
    /// false, and changes nothing, if it is not in CSV mode.
    pub fn choose_separator(&mut self, separator: Option<Separator>) -> bool {
        let csv = self.mode == Mode::Csv;
        if csv {
            self.columns.chosen = Some(separator);
            self.recheck_highlighting();
        }
        csv
    }

    /// Says whether the first row names the columns. Returns false, and changes nothing, if the buffer is
    /// not in CSV mode.
    pub fn set_column_names(&mut self, header: bool) -> bool {
        let csv = self.mode == Mode::Csv;
        if csv {
            self.columns.no_header = !header;
        }
        csv
    }

    /// Whether the first row names the columns, once they are known, or none in another mode.
    pub fn names_columns(&self) -> Option<bool> {
        (self.mode == Mode::Csv).then_some(!self.columns.no_header)
    }

    /// Whether a save writes its text as it is, whatever the settings clean, reindent, format or add: in CSV
    /// mode, and at a new place `to` whose name gives it, as a blank is a field's there and a tab at a
    /// line's end parts an empty one.
    pub(crate) fn is_saved_as_is(&self, to: Option<&Path>) -> bool {
        self.mode == Mode::Csv || to.is_some_and(|to| Mode::for_path(to) == Mode::Csv)
    }

    /// The tab, if its file's extension says it.
    fn named_tab(&self) -> Option<Separator> {
        let extension = self.path.as_deref().and_then(Path::extension)?;
        let is = |known| extension.eq_ignore_ascii_case(known);
        (is("tsv") || is("tab")).then_some(Separator::Tab)
    }

    /// Guesses the separator from how the text starts, and forgets the guess of one that may hold
    /// secrets. At most [`GUESS_BYTES`] are read, in CSV mode alone.
    pub(super) fn guess_columns(&mut self) {
        self.columns.guessed = None;
        if self.mode != Mode::Csv || self.is_secret() {
            return;
        }
        let end = (self.text).clip_offset(GUESS_BYTES.min(self.text.len()), Bias::Left);
        let start: String = self.text.chunks_in_range(0..end).collect();
        let whole = end == self.text.len() && self.loading.is_none();
        self.columns.guessed = guess(&start, whole);
    }

    /// After an edit: guesses while none is known and little is typed.
    pub(super) fn guess_typed_columns(&mut self) {
        if self.mode == Mode::Csv
            && self.columns.guessed.is_none()
            && self.text.len() <= TYPED_BYTES
        {
            self.guess_columns();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::display_map::TabWidth;
    use crate::load::decode_all;

    fn loaded(path: &str, text: &str, judged: bool) -> Buffer {
        let path = PathBuf::from(path);
        let mut buffer = Buffer::visiting(path.clone());
        if judged {
            buffer.judge_secret(Some(&[path]));
        }
        buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
        buffer
    }

    fn separator(buffer: &Buffer) -> Option<Separator> {
        buffer.columns().map(|form| form.separator)
    }

    #[test]
    fn the_separator_is_the_chosen_one_the_names_or_the_guess() {
        let mut buffer = loaded("/p/a.csv", "a;b\n1;2\n", true);
        assert_eq!(buffer.mode(), Mode::Csv);
        assert_eq!(separator(&buffer), Some(Separator::Semicolon));
        assert!(buffer.choose_separator(Some(Separator::Comma)));
        assert_eq!(separator(&buffer), Some(Separator::Comma));
        assert!(buffer.choose_separator(None));
        assert_eq!(separator(&buffer), None);
        for name in ["/p/a.tsv", "/p/a.TAB"] {
            let buffer = loaded(name, "a;b\n1;2\n", true);
            assert_eq!(separator(&buffer), Some(Separator::Tab), "{name}");
        }
        assert_eq!(separator(&loaded("/p/a.csv", "Prose.\n", true)), None);
    }

    #[test]
    fn a_buffer_that_may_hold_secrets_has_no_columns_and_no_guess() {
        for (path, judged) in [("/p/.ssh/a.csv", true), ("/p/a.csv", false)] {
            let mut buffer = loaded(path, "a;b\n1;2\n", judged);
            assert_eq!(buffer.mode(), Mode::Csv);
            assert_eq!(buffer.columns(), None, "{path}");
            assert_eq!(buffer.columns.guessed, None, "{path}");
            assert!(!buffer.can_highlight(), "{path}");
            assert!(buffer.choose_separator(Some(Separator::Comma)));
            assert_eq!(buffer.columns(), None, "{path}");
        }
        // One judged once its text is in gets its guess then, and one that turns secret loses it.
        let mut buffer = loaded("/p/a.csv", "a;b\n1;2\n", false);
        buffer.judge_secret(Some(&[PathBuf::from("/p/a.csv")]));
        assert_eq!(separator(&buffer), Some(Separator::Semicolon));
        buffer.treat_as_secret();
        assert_eq!(buffer.columns(), None);
        assert_eq!(buffer.columns.guessed, None);
    }

    #[test]
    fn the_first_row_names_the_columns_until_it_is_said_not_to() {
        let mut buffer = loaded("/p/a.csv", "a,b\n1,2\n", true);
        let header = |buffer: &Buffer| buffer.columns().map(|form| form.header);
        assert_eq!(header(&buffer), Some(true));
        assert!(buffer.set_column_names(false));
        assert_eq!(header(&buffer), Some(false));
        let mut other = loaded("/p/a.rs", "a,b\n1,2\n", true);
        assert!(!other.set_column_names(false));
        assert!(!other.choose_separator(None));
        assert_eq!(other.columns(), None);
    }
}
