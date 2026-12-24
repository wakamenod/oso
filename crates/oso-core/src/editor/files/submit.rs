//! What `RET` gives in a prompt that reads a path (ADR 0087, ADR 0141): the selected row, what
//! is typed, or a name typed whole (ADR 0252), which wins over the selected row while no row was
//! moved to, and gives a directory at once instead of going into it.
//!
//! Must not depend on: `command` or `keymap`, or the host's window, threads or I/O; the host
//! lists directories and says what it found.

use crate::complete::Candidates;
use crate::complete::path;
use crate::editor::Editor;
use crate::minibuffer::{Prompt, PromptError};

/// What a prompt says of a key that takes a row while none shown is of the path typed.
pub(in crate::editor) const NOT_LISTED: &str = "Not listed yet";

/// A name typed whole after the last `/` (ADR 0252).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whole {
    /// `.` or `..`, the directory typed or the one above it, which no row stands for.
    Dot,
    /// The row, by its index in the candidates' items, whose name is what is typed, byte for
    /// byte.
    Row(usize),
}

impl Editor {
    /// What `RET`, or `M-RET` with `typed`, gives in a prompt that reads a path, if the innermost
    /// one does: a selected directory is gone into, a selected file gives its whole path, and
    /// what is typed gives the path it names as it is, as it does when selected for naming a
    /// directory, which `C-x C-f` then lists (ADR 0141). A name typed whole, with no row moved to
    /// since, gives its row, or for a directory, `.` or `..` the directory with `/` at its end,
    /// as Emacs's `read-file-name` gives what is typed (ADR 0252).
    ///
    /// While the rows shown are of the path before, none of them is given: what is typed is, and
    /// a row moved to is refused. The host holds a person's `RET` until the listing comes
    /// ([`Editor::rows_awaited`]).
    pub(in crate::editor) fn submit_path(
        &mut self,
        typed: bool,
    ) -> Option<Result<(), PromptError>> {
        if !self.reads_path() {
            return None;
        }
        let candidates = self.prompt().and_then(Prompt::candidates);
        let on_input = candidates.is_some_and(Candidates::on_input);
        let chosen = candidates.is_some_and(Candidates::chosen);
        // A path typed with `/` at its end names a directory, which `C-x C-w` writes into.
        let slash = self.typed_text().is_some_and(|text| text.ends_with('/'));
        let wants_directory = self.file_list.wants_directory;
        if self.outdated_row_chosen() && !typed {
            self.prompt_says(NOT_LISTED);
            return Some(Err(PromptError::Invalid));
        }
        // What is typed is given, not the selected row: `M-RET`, the input selected, or a
        // directory typed for a prompt that wants one.
        let as_typed = typed || on_input || (wants_directory && slash);
        let whole = if as_typed || chosen {
            None
        } else {
            self.typed_whole()
        };
        let row = match whole {
            Some(Whole::Dot) => return self.give_typed(true),
            Some(Whole::Row(index)) => self.file_list.found.get(index),
            None if as_typed || self.file_list.outdated => None,
            None => self.selected_found(),
        };
        if let Some(found) = row {
            let looked = self.file_list.looks.get(&found.path);
            let directory = found.directory || looked.is_some_and(|looked| looked.directory);
            let bytes = looked.map_or(0, |looked| looked.bytes);
            let path = path::answered(found.path.clone(), wants_directory);
            if directory && whole.is_none() {
                return Some(self.insert_completion());
            }
            if directory {
                let mut answer = path.display().to_string();
                if !answer.ends_with('/') {
                    answer.push('/');
                }
                return Some(self.give_answer(answer));
            }
            if wants_directory {
                let shown = path::typed_form(&found.path, false, self.home.as_deref());
                self.prompt_says(format!("Not a directory: {shown}"));
                return Some(Err(PromptError::Invalid));
            }
            // A look that found 2 GiB or more makes the command ask at once (ADR 0087).
            if bytes >= crate::load::LARGE {
                self.remember_large(path.clone(), bytes);
            }
            return Some(self.give_answer(path.display().to_string()));
        }
        self.give_typed(slash)
    }

    /// Whether the rows shown are of the path before the one typed, in a prompt that reads one.
    pub(in crate::editor) fn path_rows_outdated(&self) -> bool {
        self.reads_path() && self.file_list.outdated
    }

    /// Whether a row was moved to that is of the path before the one typed.
    fn outdated_row_chosen(&self) -> bool {
        self.file_list.outdated
            && (self.prompt().and_then(Prompt::candidates))
                .is_some_and(|candidates| candidates.chosen() && !candidates.on_input())
    }

    /// Whether the innermost prompt reads a path and waits for the listing its rows come from,
    /// with no row moved to meanwhile, which would be of the path before.
    pub(in crate::editor) fn path_rows_awaited(&self) -> bool {
        self.reads_path()
            && self.file_list.outdated
            && !self.file_list.waiting.is_empty()
            && !self.outdated_row_chosen()
    }

    /// Gives the path what is typed names as it is, with `/` at its end if `slash`.
    fn give_typed(&mut self, slash: bool) -> Option<Result<(), PromptError>> {
        let wants_directory = self.file_list.wants_directory;
        let path = self.typed_file()?;
        // What is typed for a prompt that wants a directory is given only if what its listings
        // and looks say of it allows that.
        if wants_directory && let Some(refused) = self.not_a_directory(&path, slash) {
            self.prompt_says(refused);
            return Some(Err(PromptError::Invalid));
        }
        let path = path::answered(path, wants_directory);
        let mut answer = path.display().to_string();
        if slash && !answer.ends_with('/') {
            answer.push('/');
        }
        Some(self.give_answer(answer))
    }

    /// The innermost prompt's text.
    fn typed_text(&self) -> Option<String> {
        let prompt = self.prompts.last()?;
        Some(self.buffer(prompt.buffer)?.text().to_string())
    }

    /// The name typed whole after the last `/`, if it is one: `.`, `..`, or a row's name byte
    /// for byte, without a directory's `/`. The typed case decides, as on a file system that
    /// ignores case `Sub` names no row `sub/`. The selected row wins among rows of one name, as
    /// those that differ in the directories a segment matched; else the first.
    fn typed_whole(&self) -> Option<Whole> {
        let text = self.typed_text()?;
        let plan = path::plan(&text, self.home.as_deref(), &self.file_list.base);
        let last = match plan.last.as_str() {
            "" => return None,
            "." | ".." => return Some(Whole::Dot),
            // The rows are another directory's.
            _ if self.file_list.outdated => return None,
            last => last,
        };
        let candidates = self.prompt()?.candidates()?;
        let exact = |index: &usize| {
            (self.file_list.found.get(*index))
                .is_some_and(|found| found.name.strip_suffix('/').unwrap_or(&found.name) == last)
        };
        let selected = candidates.selected_item().filter(exact);
        selected
            .or_else(|| {
                (0..candidates.len())
                    .filter_map(|place| candidates.item_at(place))
                    .find(exact)
            })
            .map(Whole::Row)
    }
}
