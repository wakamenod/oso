//! The prompts that read a buffer, for `C-x b` and `C-x k` (ADR 0088), or a recent file, for
//! `C-x C-r` (ADR 0148), completing over the lists `dispatch::buffers` makes.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::{BufferPurpose, CommandId, Effects, ExecuteError, Prefix};
use oso_core::editor::{CompletionStyle, Editor};

use super::super::{Dispatcher, buffers};
use super::Reading;

/// What `ArgSpec::Buffer` asks for, or with no purpose `ArgSpec::RecentFile` (ADR 0148).
pub(super) struct ReadBuffer {
    pub(super) prompt: &'static str,
    pub(super) history: &'static str,
    pub(super) purpose: Option<BufferPurpose>,
}

impl Dispatcher {
    /// Opens the prompt that reads a buffer for the command `id`, or a recent file for `C-x C-r`,
    /// unless a prompt is selected, whose window always shows its own buffer, so these refuse
    /// there before asking anything (ADR 0072, ADR 0088, ADR 0148).
    pub(super) fn read_buffer(
        &mut self,
        editor: &mut Editor,
        id: CommandId,
        prefix: Option<Prefix>,
        read: ReadBuffer,
    ) -> (Effects, Result<(), ExecuteError>) {
        let effects = Effects {
            redraw: true,
            ..Effects::default()
        };
        if editor.prompt().is_some() {
            editor.prompt_says("Not in the minibuffer");
            return (effects, Ok(()));
        }
        let (style, items) = match read.purpose {
            // The buffers, most recent first; showing takes any name, and shows the selected
            // one in the window behind the float, as consult-buffer does (ADR 0232).
            Some(purpose) => (
                CompletionStyle {
                    given_order: true,
                    // In the browser area only a listed page: a new buffer would show in
                    // the tree (ADR 0234).
                    takes_input: purpose == BufferPurpose::Switch && !editor.area_selected(),
                    behind: purpose == BufferPurpose::Switch,
                    ..CompletionStyle::default()
                },
                buffers::candidates(editor, purpose),
            ),
            // The recent files: only a listed one, drawn behind the float on `C-M-n` and
            // `C-M-p` (ADR 0233, PR E).
            None => (
                CompletionStyle {
                    given_order: true,
                    behind: true,
                    behind_on_key: true,
                    ..CompletionStyle::default()
                },
                buffers::recent_candidates(editor),
            ),
        };
        match editor.open_completion_as(read.prompt, read.history, items, style) {
            Ok(prompt) => self.reading.push(Reading::run(id, prefix, prompt)),
            Err(error) => editor.prompt_says(error.to_string()),
        }
        (effects, Ok(()))
    }
}
