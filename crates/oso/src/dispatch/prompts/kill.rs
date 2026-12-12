//! The prompt that reads a kill for `M-y`, which waits for the clipboard first (ADR 0091).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::buffer::EditError;
use oso_core::command::{ArgSpec, Args, CommandId, Effects, Invocation, Prefix};
use oso_core::editor::Editor;
use oso_core::kill::FromClipboard;
use oso_core::minibuffer::PromptError;

use super::super::Dispatcher;
use super::Reading;

impl Dispatcher {
    /// Keeps the command `id` waiting for the clipboard, unless it is `M-y` where it could not
    /// yank, which refuses before it reads anything (ADR 0091).
    pub(super) fn wait_unless_refused(
        &mut self,
        editor: &mut Editor,
        (id, spec): (CommandId, ArgSpec),
        args: Args,
        invocation: &Invocation<'_>,
    ) {
        if matches!(spec, ArgSpec::KillEntry { .. }) {
            let refused = if editor.prompt().is_some() {
                Some("Not in the minibuffer".to_owned())
            } else {
                let read_only = editor.current().1.read_only();
                read_only.map(|reason| EditError::ReadOnly(reason).to_string())
            };
            if let Some(refused) = refused {
                editor.message(refused);
                return;
            }
        }
        self.wait_for_clipboard(editor, id, args, invocation);
    }

    /// Takes what the clipboard held into the ring, as a yank does, and opens the `M-y` list
    /// for the command `id` (ADR 0091).
    pub(in crate::dispatch) fn read_kill(
        &mut self,
        editor: &mut Editor,
        (id, prefix): (CommandId, Option<Prefix>),
        prompt: &'static str,
        answer: &FromClipboard,
    ) -> Effects {
        if let FromClipboard::Text {
            text,
            concealed,
            fingerprint,
        } = answer
        {
            editor.take_from_clipboard(text.clone(), *concealed, *fingerprint);
        }
        match editor.open_kill_list(prompt) {
            Ok(prompt) => self.reading.push(Reading::run(id, prefix, prompt)),
            Err(PromptError::Invalid) => editor.message("Kill ring is empty"),
            Err(error) => editor.prompt_says(error.to_string()),
        }
        // As a command's end: the window behind draws the selected kill put in (ADR 0233, PR F).
        editor.follow_cursor();
        Effects {
            redraw: true,
            ..Effects::default()
        }
    }
}
