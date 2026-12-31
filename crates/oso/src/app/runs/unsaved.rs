//! The question about unsaved files before a run (ADR 0361): it reads the disk, so its root's
//! files with unsaved edits are saved first, if the person says so.
//!
//! Must not depend on: files. The saver writes, and the editor keeps how each save went.
//!
//! - One question for all the files, at each run that finds some.
//! - A save that goes on already is waited for, and is no question.
//! - The run starts once every save ended well. After one that did not, nothing runs.
//! - The run that goes on for the root is stopped only then, so a question left with `C-g`
//!   changes nothing.

use std::path::Path;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::minibuffer::PromptId;

use super::{App, Asked};
use crate::commands::runs::{UNSAVED, UNSAVED_ANSWERS};
use crate::commands::shown_place;

/// The most cells of a file's place that the question and the message say.
const PLACE_CELLS: usize = 40;

/// A command that waits for its root's files.
pub(super) struct Held {
    pub(super) asked: Asked,
    waits: Waits,
}

impl Held {
    /// `asked`, which a save of the person's asked for.
    pub(super) fn on_save(asked: Asked) -> Self {
        Self {
            asked,
            waits: Waits::OnSave,
        }
    }
}

/// What it waits for.
#[derive(Clone, Copy)]
enum Waits {
    /// For the saves that went on as it came.
    Settle,
    /// For the answer to this question.
    Answer(PromptId),
    /// For the saves the person agreed to.
    Saves,
    /// For every save that goes on, as one of the person's asked for it (`runs/on_save.rs`).
    OnSave,
}

impl App {
    /// Runs `asked` in place of what runs for its root, once the root's files are on disk or the
    /// person said to run it with those that are.
    pub(super) fn run_with_files(&mut self, asked: Asked) {
        self.runs.held.retain(|held| held.asked.root != asked.root);
        self.runs.held.push(Held {
            asked,
            waits: Waits::Settle,
        });
    }

    /// The person answered the question about unsaved files: saves them first if `save`.
    pub(super) fn unsaved_answered(&mut self, save: bool) {
        let answered = (self.runs.held.iter())
            .position(|held| matches!(held.waits, Waits::Answer(id) if !self.is_open(id)));
        let Some(at) = answered else {
            return;
        };
        if !save {
            let held = self.runs.held.remove(at);
            return self.replace_run(held.asked);
        }
        let held = &mut self.runs.held[at];
        held.waits = Waits::Saves;
        self.editor.save_for_run(&held.asked.root);
        let _ = self.spawn_saves(false);
    }

    /// Lets go of what waits to run for `root`. Returns whether something did.
    pub(super) fn let_held_go(&mut self, root: &Path) -> bool {
        let before = self.runs.held.len();
        self.runs.held.retain(|held| held.asked.root != root);
        self.runs.held.len() < before
    }

    /// Takes each command that waits as far as it goes now.
    pub(super) fn step_held(&mut self) {
        for held in std::mem::take(&mut self.runs.held) {
            if let Some(held) = self.step_one(held) {
                self.runs.held.push(held);
            }
        }
    }

    /// Takes `held` as far as it goes, and gives it back if it still waits.
    fn step_one(&mut self, mut held: Held) -> Option<Held> {
        let root = &held.asked.root;
        match held.waits {
            Waits::Settle => {
                let unsaved = self.editor.run_unsaved(root);
                if unsaved.saving {
                    return Some(held);
                }
                self.request_redraw();
                if unsaved.files.is_empty() {
                    self.replace_run(held.asked);
                    return None;
                }
                let question = question(&self.editor, root, &unsaved.files);
                match (self.editor).ask_keyed(question, UNSAVED, UNSAVED_ANSWERS) {
                    Ok(question) => held.waits = Waits::Answer(question),
                    Err(e) => {
                        self.editor.echo(e.to_string());
                        return None;
                    }
                }
                Some(held)
            }
            Waits::OnSave => {
                let unsaved = self.editor.run_unsaved(root);
                if unsaved.saving {
                    return Some(held);
                }
                self.saves_ended(held.asked, &unsaved.files);
                None
            }
            // `C-g` closed it with no answer.
            Waits::Answer(question) => self.is_open(question).then_some(held),
            Waits::Saves => {
                let Some(failed) = self.editor.run_saved(root) else {
                    return Some(held);
                };
                self.request_redraw();
                if failed.is_empty() {
                    self.replace_run(held.asked);
                } else {
                    let said = not_saved(&self.editor, root, &failed);
                    self.editor.error(said);
                }
                None
            }
        }
    }

    pub(in crate::app) fn is_open(&self, question: PromptId) -> bool {
        (self.editor.prompts().iter()).any(|prompt| prompt.id() == question)
    }
}

/// The place of `buffer`'s file from `root`.
pub(super) fn place(editor: &Editor, root: &Path, buffer: BufferId) -> String {
    let path = editor.buffer(buffer).and_then(|buffer| buffer.path());
    path.map_or_else(
        || "A file".to_owned(),
        |path| {
            let path = path.strip_prefix(root).unwrap_or(path);
            shown_place(path, editor.home(), PLACE_CELLS)
        },
    )
}

/// What is asked about `files`, of which there is one at least.
fn question(editor: &Editor, root: &Path, files: &[BufferId]) -> String {
    match files {
        [one] => format!("Save {} before the run?", place(editor, root, *one)),
        files => format!("Save {} unsaved files before the run?", files.len()),
    }
}

/// Why nothing ran: the files that `failed` to be saved, of which there is one at least.
fn not_saved(editor: &Editor, root: &Path, failed: &[BufferId]) -> String {
    let changed = |id: &&BufferId| editor.buffer(**id).is_some_and(|b| b.changed_on_disk());
    let first = failed.iter().find(changed).or(failed.first());
    let named = first.map_or_else(String::new, |id| place(editor, root, *id));
    let more = match failed.len() {
        0 | 1 => String::new(),
        2 => " and 1 more file".to_owned(),
        files => format!(" and {} more files", files - 1),
    };
    let was = if more.is_empty() { "was" } else { "were" };
    // `C-x s` asks about such a file by itself.
    let why = if first.as_ref().is_some_and(changed) {
        ": changed on disk, see C-x s"
    } else {
        ""
    };
    format!("Not run: {named}{more} {was} not saved{why}")
}

#[cfg(test)]
mod tests;
