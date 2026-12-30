//! The list of what a name in a session's composer may stand for (ADR 0373): a prompt over the
//! composer that completes over the names the host gives, with what the selected one stands for at
//! its right.
//!
//! Must not depend on: `command` or `keymap`, or what a name means, which the host works out.
//!
//! - Whatever closes it, what was typed in it goes to the composer, after the `@` there: nothing
//!   typed is lost, and nothing typed after the `@` is ever a key of the composer's.
//! - A name goes in, and counts as chosen ([`Editor::mark_chosen`]), only once a frame drew its row
//!   as the selected one. Until then an answer changes nothing: the list stays, and shows the row.
//!   A keyboard macro draws no frames, so its answer goes in, and is not marked.
//! - A row that stands for nothing says why, and is never taken.

mod files;

use std::sync::Arc;

pub use files::{FilePut, PutFile, ReferenceFiles};

use super::Editor;
use super::completion::CompletionStyle;
use super::messages::row_text;
use std::path::PathBuf;

use crate::buffer::{BufferId, Replacement};
use crate::complete::Candidate;
use crate::minibuffer::{Prompt, PromptError, PromptId};
use crate::sum_tree::Bias;
use crate::syntax::Highlight;

/// A name listed.
#[derive(Clone, PartialEq, Eq)]
pub struct ReferenceRow {
    /// The name, without its `@`.
    pub name: &'static str,
    /// What it stands for in a few words, or why nothing.
    pub said: String,
    /// The text it stands for, for the preview.
    pub text: String,
    /// Its colours, run by run, as lengths in bytes; what they leave has none.
    pub colours: Vec<(usize, Option<Highlight>)>,
    /// It stands for nothing now.
    pub refused: bool,
}

impl std::fmt::Debug for ReferenceRow {
    /// Without the text, which belongs in no log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReferenceRow")
            .field("name", &self.name)
            .field("refused", &self.refused)
            .finish_non_exhaustive()
    }
}

/// The list open, over which composer, and the row a frame last drew as selected.
#[derive(Debug)]
pub(super) struct ReferenceList {
    prompt: PromptId,
    buffer: BufferId,
    /// The session's transcript, which the composer is docked under.
    host: Option<BufferId>,
    rows: Vec<ReferenceRow>,
    /// The `@` is in the composer already.
    typed: bool,
    /// The project's files, listed after the names.
    files: Option<ReferenceFiles>,
    drawn: Option<usize>,
    chosen: Option<Choice>,
}

/// How the list was answered.
#[derive(Clone, Debug)]
enum Choice {
    /// With a name: how many bytes typed stand for it, and whether its row was drawn.
    Name {
        name: &'static str,
        typed: usize,
        drawn: bool,
    },
    /// With the file at this whole path, which puts this in, whatever was typed.
    File(PathBuf, FilePut),
}

impl Editor {
    /// Opens the list of `rows`, and of `files` after them as they are found, over the selected buffer,
    /// a composer, after the `@` typed there if `typed`.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with as many prompts open as may be. Nothing changes.
    pub fn open_reference_list(
        &mut self,
        rows: Vec<ReferenceRow>,
        typed: bool,
        files: Option<ReferenceFiles>,
    ) -> Result<PromptId, PromptError> {
        let items: Arc<[Candidate]> = (rows.iter())
            .map(|row| Candidate::new(row.name, "", row.said.clone()))
            .collect();
        let buffer = self.current().0.buffer();
        let host = self.current().0.docked().map(|(host, _)| host);
        let style = CompletionStyle {
            // A walk puts what it finds in an order of its own.
            given_order: files.is_none(),
            preview: true,
            ..CompletionStyle::default()
        };
        let prompt = self.open_completion_as("Reference:", "", items, style)?;
        if let Some(files) = &files {
            self.walk_references(prompt, &rows, files);
        }
        self.reference_list = Some(ReferenceList {
            prompt,
            buffer,
            host,
            rows,
            typed,
            files,
            drawn: None,
            chosen: None,
        });
        Ok(prompt)
    }

    /// The list, while it is the innermost prompt.
    fn listed_references(&self) -> Option<&ReferenceList> {
        let innermost = self.prompt()?.id();
        (self.reference_list.as_ref()).filter(|list| list.prompt == innermost)
    }

    /// Whether the innermost prompt lists names for a composer.
    pub fn lists_references(&self) -> bool {
        self.listed_references().is_some()
    }

    /// The row selected now, while the innermost prompt lists them.
    pub(super) fn selected_reference(&self) -> Option<usize> {
        self.listed_references()?;
        self.prompt()?.candidates()?.selected_item()
    }

    /// The text of row `at` of the list open.
    pub(super) fn reference_text(&self, at: u64) -> Option<&str> {
        let at = usize::try_from(at).ok()?;
        (self.listed_references()?.rows.get(at)).map(|row| row.text.as_str())
    }

    /// The first `rows` lines of the text of row `at`, each cut to `columns` characters and escaped,
    /// in pieces of one colour. Reads no more than those lines.
    pub fn reference_preview(
        &self,
        at: u64,
        rows: usize,
        columns: usize,
    ) -> Vec<Vec<(String, Option<Highlight>)>> {
        let row = usize::try_from(at).ok().and_then(|at| {
            let list = self.listed_references()?;
            list.rows.get(at)
        });
        row.map_or_else(Vec::new, |row| coloured(row, rows, columns))
    }

    /// Whether the name shown at `place` of the innermost prompt stands for nothing, if it lists
    /// them: its row is drawn faded.
    pub fn reference_refused(&self, place: usize) -> Option<bool> {
        let list = self.listed_references()?;
        let item = self.prompt()?.candidates()?.item_at(place)?;
        let file = || self.put_of(item).map(|put| put.is_none());
        (list.rows.get(item).map(|row| row.refused)).or_else(file)
    }

    /// A frame is about to draw the list as it is: its selected row is one the person may take.
    pub fn note_references_drawn(&mut self) {
        let selected = self.selected_reference();
        if self.lists_references()
            && let Some(list) = &mut self.reference_list
        {
            list.drawn = selected;
        }
        self.drop_still_finding();
    }

    /// What is typed in the list, while it is the innermost prompt, and whether a row matches it, or
    /// still may, as files are being found.
    pub fn typed_reference(&self) -> Option<(String, bool)> {
        self.listed_references()?;
        let prompt = self.prompt()?;
        let typed = self.buffer(prompt.buffer)?.text().to_string();
        let matches = prompt.candidates()?.selected_item().is_some();
        Some((typed, matches || self.project_files_pending()))
    }

    /// The person ended `name` by typing on past it: it goes in, the text typed after it with it,
    /// and counts as chosen if its row was drawn as the selected one.
    pub fn end_reference(&mut self, name: &'static str) {
        let drawn = (self.listed_references())
            .and_then(|list| list.rows.get(list.drawn?))
            .is_some_and(|row| row.name == name && !row.refused);
        self.close_references(Some(Choice::Name {
            name,
            typed: name.len(),
            drawn,
        }));
    }

    /// Closes the list, what is typed in it going to the composer as it is.
    pub fn leave_references(&mut self) {
        self.close_references(None);
    }

    /// The person answers the list, or leaves it if `typed`, as `M-RET` does: `None` while another
    /// prompt is the innermost.
    pub(super) fn answer_references(&mut self, typed: bool) -> Option<Result<(), PromptError>> {
        let list = self.listed_references()?;
        let Some(at) = self.selected_reference().filter(|_| !typed) else {
            if !typed && self.says_still_finding() {
                return Some(Err(PromptError::Invalid));
            }
            self.leave_references();
            return Some(Ok(()));
        };
        let drawn = list.drawn == Some(at);
        if !drawn && !self.macro_replaying() {
            return Some(Ok(()));
        }
        if let Some(put) = self.put_of(at) {
            let Some(put) = put else {
                self.prompt_says("This file's name cannot go in a message");
                return Some(Err(PromptError::Invalid));
            };
            let path = self.reference_path(at)?;
            self.close_references(Some(Choice::File(path, put)));
            return Some(Ok(()));
        }
        let row = list.rows.get(at)?;
        if row.refused {
            let why = row.said.clone();
            self.prompt_says(why);
            return Some(Err(PromptError::Invalid));
        }
        let name = row.name;
        let typed = (self.typed_reference()).map_or(0, |(typed, _)| typed.len());
        self.close_references(Some(Choice::Name { name, typed, drawn }));
        Some(Ok(()))
    }

    fn close_references(&mut self, chosen: Option<Choice>) {
        if !self.lists_references() {
            return;
        }
        if let Some(list) = &mut self.reference_list {
            list.chosen = chosen;
        }
        self.close_innermost();
    }

    /// As prompt `closed`, whose text was `typed`, has closed: puts the name chosen, or what was
    /// typed, in the composer at point, if it still is selected and takes text.
    pub(super) fn references_closed(&mut self, closed: PromptId, typed: &str) {
        let Some(list) = self.reference_list.take_if(|list| list.prompt == closed) else {
            return;
        };
        if self.current().0.buffer() != list.buffer || self.current().1.read_only().is_some() {
            return;
        }
        self.reference_preview.reset();
        let (name, rest, drawn) = match list.chosen {
            Some(Choice::File(path, put)) => {
                return self.put_file(list.buffer, list.typed, path, &put);
            }
            Some(Choice::Name {
                name,
                typed: of,
                drawn,
            }) => (name, typed.get(of..).unwrap_or_default(), drawn),
            None => ("", typed, false),
        };
        let sign = if list.typed || name.len() + rest.len() == 0 {
            ""
        } else {
            "@"
        };
        let text = format!("{sign}{name}{rest}");
        if text.is_empty() {
            return;
        }
        let at = self.current().0.selections.primary().cursor;
        let edit = Replacement {
            range: at..at,
            text: &text,
        };
        if self.apply_edits(list.buffer, &[edit]).is_err() {
            return;
        }
        if drawn {
            // The sign typed before it is of the name.
            let start = self.sign_start(at, list.typed);
            let end = at + sign.len() + name.len();
            self.mark_chosen(list.buffer, start..end);
        }
        self.after_put(at + text.len());
    }

    /// Where the sign before `at` in the selected buffer starts, `@` or the wider `＠`, if it was
    /// `typed`; else `at`.
    fn sign_start(&self, at: usize, typed: bool) -> usize {
        let text = self.current().1.text();
        match typed {
            true => text.clip_offset(at.saturating_sub(1), Bias::Left),
            false => at,
        }
    }

    /// Puts `put` in composer `buffer` at point, in place of the sign if it was `typed`, for the file at
    /// `path`.
    fn put_file(&mut self, buffer: BufferId, typed: bool, path: PathBuf, put: &FilePut) {
        let at = self.current().0.selections.primary().cursor;
        let start = self.sign_start(at, typed);
        let edit = Replacement {
            range: start..at,
            text: &put.text,
        };
        if self.apply_edits(buffer, &[edit]).is_err() {
            return;
        }
        self.after_put(start + put.text.len());
        if put.attaches {
            let word = start + put.text.len() - put.text.trim_start().len();
            self.mark_file(buffer, word..word + put.text.trim().len(), path);
        } else {
            self.message("Only the path goes: nothing in the file is sent");
        }
    }

    /// One cursor, at `at`, in the composer something was put in.
    fn after_put(&mut self, at: usize) {
        let selections = &mut self.current_mut().0.selections;
        selections.keep_primary();
        selections.move_primary(at);
        self.follow_cursor();
    }

    /// The character before the composer's `@`, or before point if none was typed.
    fn before_reference(&self) -> Option<char> {
        let list = self.listed_references()?;
        let window = self.window_by_id(self.prompt()?.beneath)?;
        let text = self.buffer(list.buffer)?.text();
        let at = window.selections.primary().cursor;
        let before = |at: usize| text.clip_offset(at.saturating_sub(1), Bias::Left);
        let start = if list.typed { before(at) } else { at };
        text.slice(before(start)..start)
            .to_string()
            .chars()
            .next_back()
    }
}

/// The lines of `row`'s text as [`Editor::reference_preview`] gives them.
fn coloured(
    row: &ReferenceRow,
    rows: usize,
    columns: usize,
) -> Vec<Vec<(String, Option<Highlight>)>> {
    let mut runs = row.colours.iter().copied();
    let (mut left, mut colour) = runs.next().unwrap_or((usize::MAX, None));
    let mut lines = Vec::new();
    for line in row.text.split_inclusive('\n').take(rows) {
        let mut pieces: Vec<(String, Option<Highlight>)> = Vec::new();
        for (cell, c) in line.chars().enumerate() {
            while left == 0 {
                (left, colour) = runs.next().unwrap_or((usize::MAX, None));
            }
            left = left.saturating_sub(c.len_utf8());
            if c == '\n' || cell >= columns {
                continue;
            }
            match pieces.last_mut() {
                Some((piece, of)) if *of == colour => piece.push(c),
                _ => pieces.push((c.to_string(), colour)),
            }
        }
        for (piece, _) in &mut pieces {
            *piece = row_text(piece);
        }
        lines.push(pieces);
    }
    lines
}

/// What `prompt` holds, for [`Editor::references_closed`]: only the list's is ever read.
pub(super) fn typed_in(editor: &Editor, prompt: &Prompt) -> Option<String> {
    let list = editor.reference_list.as_ref()?;
    let buffer = editor
        .buffer(prompt.buffer)
        .filter(|_| list.prompt == prompt.id)?;
    Some(buffer.text().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::{Buffer, Mode};
    use crate::editor::Preview;

    fn row(name: &'static str, refused: bool) -> ReferenceRow {
        ReferenceRow {
            name,
            said: format!("about {name}"),
            text: format!("text of {name}\nmore"),
            colours: vec![(5, None), (2, Some(Highlight::Keyword)), (99, None)],
            refused,
        }
    }

    /// A composer that holds `text`, point at its end, with the list open after its `@` if `typed`.
    fn listing(text: &str, typed: bool) -> (Editor, BufferId) {
        let mut buffer = Buffer::from_text("*compose: x*", text);
        buffer.set_mode(Mode::Composer);
        let mut editor = Editor::default();
        let id = editor.add_buffer(buffer);
        editor.show(id);
        editor.current_mut().0.selections.move_primary(text.len());
        let rows = vec![
            row("cursor", false),
            row("region", true),
            row("diagnostics", false),
        ];
        editor.open_reference_list(rows, typed, None).unwrap();
        (editor, id)
    }

    fn type_in(editor: &mut Editor, text: &str) {
        let prompt = editor.prompt().unwrap().buffer();
        let at = editor.buffer(prompt).unwrap().text().len();
        let edit = Replacement {
            range: at..at,
            text,
        };
        editor.apply_edits(prompt, &[edit]).unwrap();
        editor.match_completion();
    }

    fn draft(editor: &Editor, id: BufferId) -> String {
        editor.buffer(id).unwrap().text().to_string()
    }

    #[test]
    fn the_row_drawn_goes_in_after_the_sign_as_chosen() {
        let (mut editor, id) = listing("why @", true);
        let Some(Preview::Text { entry }) = editor.preview() else {
            panic!("no preview");
        };
        assert_eq!(
            editor.kill_preview(entry, 5, 20),
            ["text of cursor", "more"]
        );
        // In pieces of one colour, cut at the columns there are.
        let piece = |text: &str, colour| (text.to_owned(), colour);
        assert_eq!(
            editor.reference_preview(entry, 5, 10),
            [
                vec![
                    piece("text ", None),
                    piece("of", Some(Highlight::Keyword)),
                    piece(" cu", None),
                ],
                vec![piece("more", None)],
            ]
        );
        editor.note_references_drawn();
        editor.submit_prompt().unwrap();
        assert!(editor.prompt().is_none());
        assert_eq!(draft(&editor, id), "why @cursor");
        assert!(editor.is_chosen(id, &(4..11)));
        assert_eq!(editor.window().selections.primary().cursor, 11);
        editor.undo().unwrap();
        assert_eq!(draft(&editor, id), "why @", "one step");
    }

    /// The row a key selected is not taken before a frame showed it.
    #[test]
    fn no_answer_takes_a_row_not_drawn_as_selected() {
        let (mut editor, id) = listing("@", true);
        editor.submit_prompt().unwrap();
        assert!(editor.lists_references(), "never drawn");
        editor.note_references_drawn();
        type_in(&mut editor, "diag");
        editor.submit_prompt().unwrap();
        assert!(editor.lists_references(), "another row was drawn");
        assert_eq!(draft(&editor, id), "@");
        editor.note_references_drawn();
        editor.submit_prompt().unwrap();
        assert_eq!(draft(&editor, id), "@diagnostics");
        assert!(editor.is_chosen(id, &(0..12)));
    }

    #[test]
    fn a_row_that_stands_for_nothing_says_why_and_stays() {
        let (mut editor, id) = listing("@", true);
        type_in(&mut editor, "reg");
        editor.note_references_drawn();
        assert_eq!(editor.reference_refused(0), Some(true));
        assert_eq!(editor.submit_prompt(), Err(PromptError::Invalid));
        let said = editor.prompt().unwrap().message();
        assert_eq!(said, Some("about region"));
        assert_eq!(draft(&editor, id), "@");
    }

    #[test]
    fn what_was_typed_goes_to_the_composer_however_the_list_closes() {
        type Close = fn(&mut Editor);
        let closes: [Close; 3] = [
            |editor| assert!(matches!(editor.quit(), crate::editor::Quit::Prompt)),
            |editor| editor.submit_typed().unwrap(),
            |editor| editor.leave_references(),
        ];
        for close in closes {
            let (mut editor, id) = listing("a @", true);
            type_in(&mut editor, "cur");
            editor.note_references_drawn();
            close(&mut editor);
            assert!(editor.prompt().is_none());
            assert_eq!(draft(&editor, id), "a @cur");
            assert_eq!(editor.window().selections.primary().cursor, 6);
        }
        // An answer with no match leaves it too, with no line break.
        let (mut editor, id) = listing("@", true);
        type_in(&mut editor, "src/a");
        assert_eq!(editor.typed_reference(), Some(("src/a".into(), false)));
        editor.submit_prompt().unwrap();
        assert_eq!(draft(&editor, id), "@src/a");
    }

    #[test]
    fn a_name_typed_whole_is_chosen_only_if_its_row_was_drawn() {
        for drawn in [true, false] {
            let (mut editor, id) = listing("＠", true);
            type_in(&mut editor, "cursor");
            if drawn {
                editor.note_references_drawn();
            }
            type_in(&mut editor, " ");
            editor.end_reference("cursor");
            assert_eq!(draft(&editor, id), "＠cursor ");
            assert_eq!(editor.is_chosen(id, &(0..9)), drawn);
        }
        let (mut editor, id) = listing("@", true);
        type_in(&mut editor, "region");
        editor.note_references_drawn();
        type_in(&mut editor, " ");
        editor.end_reference("region");
        assert!(!editor.is_chosen(id, &(0..7)), "it stands for nothing");
    }

    /// `TAB` puts the row's name in the prompt, without the `@` that the composer has.
    #[test]
    fn a_name_put_in_the_prompt_brings_no_second_sign() {
        let (mut editor, id) = listing("@", true);
        editor.note_references_drawn();
        editor.insert_completion().unwrap();
        editor.match_completion();
        editor.leave_references();
        assert_eq!(draft(&editor, id), "@cursor");
    }

    #[test]
    fn a_list_asked_for_brings_its_sign_and_left_empty_brings_nothing() {
        let (mut editor, id) = listing("a ", false);
        editor.leave_references();
        assert_eq!(draft(&editor, id), "a ");
        let (mut editor, id) = listing("a ", false);
        editor.note_references_drawn();
        editor.submit_prompt().unwrap();
        assert_eq!(draft(&editor, id), "a @cursor");
        assert!(editor.is_chosen(id, &(2..9)));
    }
}
