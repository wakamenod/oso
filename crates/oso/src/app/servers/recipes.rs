//! Running a justfile's recipe, picked among just-lsp's code actions (ADR 0349): the checks, the
//! question, and its `y`, which runs `just` as `shell_command` runs a program.
//!
//! Must not depend on: processes or the file system; `shell_command`'s thread finds `just` and
//! starts it.
//!
//! - Picking a recipe runs nothing. Only the `y` of its own question does, once.
//! - The recipe and the file are those in the command's arguments, never the action's title. The
//!   file must be the one of the buffer asked about, in a trusted project.
//! - The trust is looked at as the question opens, again at `y`, and by the thread just before
//!   `just` starts.
//! - The server is never sent the command: nothing here asks it, and its session refuses it.

use std::path::Path;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::minibuffer::PromptId;
use oso_lsp::protocol::Recipe;

use super::super::App;
use super::actions::said_of;
use super::read_back;
use crate::channel::diagnostics::server_text;
use crate::git::TrustedRoot;

/// The recipe that waits for its question's answer, and the buffer it was picked in.
#[derive(Debug)]
pub(super) struct Waiting {
    buffer: BufferId,
    recipe: Recipe,
    question: PromptId,
}

/// Why `recipe`, whose action has an edit too if `edits`, does not run from a buffer visiting
/// `file`, if it does not.
fn refused(recipe: &Recipe, edits: bool, file: Option<&Path>) -> Option<&'static str> {
    if edits {
        Some("oso runs no recipe of an action that edits too")
    } else if file.and_then(read_back).as_ref() != Some(&recipe.file) {
        Some("its recipe is in another file than this buffer's")
    } else if recipe.needs_arguments {
        Some("this recipe takes arguments: run it in a terminal")
    } else {
        None
    }
}

/// The question before `recipe` runs, its file named from `root`, as last saved if the buffer is
/// `modified`: `just` reads the file.
fn question_of(recipe: &Recipe, root: &Path, modified: bool) -> String {
    let file = recipe.file.strip_prefix(root).unwrap_or(&recipe.file);
    let file = server_text(&file.to_string_lossy(), false);
    let saved = if modified { " as last saved" } else { "" };
    let name = &recipe.name;
    format!("Run recipe {name} in {file}{saved}? It runs this project's code")
}

impl App {
    /// The person picked the action `title` of the server `name`, whose command runs `recipe`:
    /// asks before anything runs, or says why it cannot run.
    pub(super) fn ask_recipe(
        &mut self,
        (name, title): (&str, &str),
        buffer: BufferId,
        (recipe, edits): (Result<Recipe, &'static str>, bool),
    ) {
        match self.recipe_question(buffer, recipe, edits) {
            Ok((recipe, question)) => match self.editor.ask(question, "lsp-run-recipe") {
                Ok(question) => {
                    self.servers.recipe = Some(Waiting {
                        buffer,
                        recipe,
                        question,
                    });
                }
                Err(e) => self.editor.echo(e.to_string()),
            },
            Err(why) => {
                self.editor.message_unlogged(said_of(name, why, title));
            }
        }
        self.request_redraw();
    }

    /// The recipe to run, picked in `buffer`, and its question, or why it does not run.
    fn recipe_question(
        &self,
        buffer: BufferId,
        recipe: Result<Recipe, &'static str>,
        edits: bool,
    ) -> Result<(Recipe, String), &'static str> {
        if cfg!(windows) {
            return Err("running a recipe is not supported on Windows yet");
        }
        let recipe = recipe?;
        let shown = self.editor.buffer(buffer).ok_or("its buffer is gone")?;
        if let Some(why) = refused(&recipe, edits, shown.path()) {
            return Err(why);
        }
        let trust = self.recipe_trust(buffer).ok_or(UNTRUSTED)?;
        let question = question_of(&recipe, trust.path(), shown.is_modified());
        Ok((recipe, question))
    }

    /// The root of `buffer`'s project, if the person trusts it now.
    fn recipe_trust(&self, buffer: BufferId) -> Option<TrustedRoot> {
        let project = self.editor.buffer(buffer).and_then(Buffer::project)?;
        TrustedRoot::of(&self.editor, project)
    }

    /// `lsp-run-recipe`, the question's `y`: runs the recipe that waits.
    pub(super) fn run_recipe(&mut self) {
        // Only the `y` of its own question, which has closed by now.
        if self.recipe_question_open() {
            return;
        }
        let Some(Waiting { buffer, recipe, .. }) = self.servers.recipe.take() else {
            return;
        };
        match self.recipe_trust(buffer) {
            Some(trust) => self.start_recipe(recipe, trust),
            None => self.editor.message(format!("No recipe ran: {UNTRUSTED}")),
        }
        self.request_redraw();
    }

    fn recipe_question_open(&self) -> bool {
        (self.servers.recipe.as_ref()).is_some_and(|waiting| {
            (self.editor.prompts().iter()).any(|prompt| prompt.id() == waiting.question)
        })
    }

    /// At each sync, after the commands' requests: a question that closed with no `y`, by `n` or
    /// `C-g`, lets its recipe go.
    pub(super) fn step_recipe(&mut self) {
        if !self.recipe_question_open() {
            self.servers.recipe = None;
        }
    }
}

/// Why no recipe runs in a project that is not trusted, or in none.
const UNTRUSTED: &str = "this buffer is in no trusted project";

#[cfg(test)]
mod tests;
