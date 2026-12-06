//! Numbers a command reads: a prefix argument that stands for one, and the line
//! `consult-goto-line` reads, which the window behind its float shows as it is typed (ADR 0233).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::{Args, CommandId, Effects, ExecuteError, Invocation, Prefix};
use oso_core::editor::Editor;

use super::super::{Dispatcher, Step};
use super::Reading;

/// Whether `prefix` stands for a number a command reads: digits or a minus, and not `C-u`
/// alone, which says nothing of a number.
pub(super) fn stands_for_number(prefix: Option<Prefix>) -> Option<isize> {
    match prefix {
        Some(Prefix::Universal(_)) | None => None,
        Some(prefix) => Some(prefix.value()),
    }
}

impl Dispatcher {
    /// Runs the command `id` on the line its numeric prefix argument gives, or opens
    /// `consult-goto-line`'s prompt, which says `prompt` and keeps its answers in `history`, and
    /// keeps the command waiting for it with its prefix argument.
    pub(super) fn read_line(
        &mut self,
        editor: &mut Editor,
        (id, args): (CommandId, Args),
        invocation: Invocation<'_>,
        (prompt, history): (&'static str, &'static str),
    ) -> (Effects, Result<(), ExecuteError>) {
        if let Some(n) = stands_for_number(args.raw()) {
            let answer = n.to_string();
            let invocation = Invocation {
                answer: Some(&answer),
                ..invocation
            };
            return self.execute(editor, id, Args::NONE, invocation, Step::MayJoin);
        }
        match editor.open_line_prompt(prompt, history) {
            Ok(prompt) => self.reading.push(Reading::run(id, args.raw(), prompt)),
            // The innermost prompt is where the person looks.
            Err(error) => editor.prompt_says(error.to_string()),
        }
        let effects = Effects {
            redraw: true,
            ..Effects::default()
        };
        (effects, Ok(()))
    }
}
