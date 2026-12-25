//! The prompt of what a `DirectoryAndTextOnPrefix` command reads before its directory, such as the
//! program a session runs on (ADR 0341): one of the candidates the host keeps, if it keeps any.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::{Choice, CommandId, Effects, ExecuteError, Prefix};
use oso_core::editor::{CompletionStyle, Editor};

use super::super::Dispatcher;
use super::paths::{redraw, refused_in_a_prompt};
use super::{Reading, TextPrompt, Then};

impl Dispatcher {
    /// Opens the prompt of `choice`, while the host keeps candidates for it, of a
    /// `DirectoryAndTextOnPrefix` command, then its directory's, `directory` (ADR 0341).
    pub(super) fn read_choice(
        &mut self,
        editor: &mut Editor,
        command: (CommandId, Option<Prefix>),
        choice: Option<Choice>,
        directory: (&'static str, &'static str),
        then: TextPrompt,
    ) -> (Effects, Result<(), ExecuteError>) {
        let read = choice.map(|choice| (choice, editor.listed_candidates(choice.list)));
        let Some((choice, items)) = read.filter(|(_, items)| !items.is_empty()) else {
            return self.read_directory(editor, command, directory, (then, None));
        };
        if let Some(refused) = refused_in_a_prompt(editor) {
            return refused;
        }
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        match editor.open_completion_as(choice.prompt, choice.history, items, style) {
            Ok(prompt) => self.reading.push(Reading {
                then: Then::ChoiceThenDirectory(directory, then),
                ..Reading::run(command.0, command.1, prompt)
            }),
            Err(error) => editor.prompt_says(error.to_string()),
        }
        (redraw(), Ok(()))
    }
}
