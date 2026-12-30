//! The layers a key opens over the buffer's for a while, closed by any command not their own
//! (ADR 0115, ADR 0138): `C-x TAB`'s, the completion popup's (step 9), which typing into the
//! buffer keeps open and narrows, and a server's description at point (step 10), which then
//! closes for good, the command running as it always does; a key no keymap binds, a menu and
//! the mouse close each.
//! After a command, the popup follows its word, and the person's typing is noted for
//! completing by itself (step 9b). While the popup previews its selected row, any of the
//! person's commands but the popup's own inserts that row first, and anything else's takes the
//! preview away with the popup (ADR 0238).
//! A snippet's layer (ADR 0379) stays through any command that leaves the cursor in it.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::CommandId;
use oso_core::editor::Editor;

use super::{Dispatcher, Step};

/// Closes every layer a key opened for a while: for a key no keymap binds, a menu that opens,
/// or a press or a wheel turn of the mouse, each the person's, which first inserts the
/// completion popup's previewed row (ADR 0238).
pub(super) fn close_all(editor: &mut Editor) {
    editor.commit_completion_preview();
    editor.set_indent_rigidly_layer(false);
    editor.close_completion_popup();
    editor.close_hover();
}

impl Dispatcher {
    /// After command `id` ran, `ran` well: the completion popup follows the word, and the
    /// person's own typing is noted, which may ask for completions (ADR 0138, step 9b): never
    /// the agent's, a replayed macro's or a host's.
    pub(super) fn after_command(&self, editor: &mut Editor, id: CommandId, ran: bool) {
        editor.follow_completion_popup();
        editor.follow_snippet();
        // A popup asks a server, so a macro's replay asks none.
        if ran && self.persons_typing(editor, id) && !editor.macro_replaying() {
            editor.note_completion_typed();
        }
        // `C-g` stops a rename that waits for its server (ADR 0138, step 14, Q7).
        if ran && self.rename_waits && !self.not_input && self.keymaps.keyboard_quit == Some(id) {
            editor.request_server(oso_core::editor::ServerRequest::CancelRename);
        }
        // And a format that waits for its server (ADR 0192, step 5).
        if ran && self.format_waits && !self.not_input && self.keymaps.keyboard_quit == Some(id) {
            editor.request_server(oso_core::editor::ServerRequest::CancelFormat);
        }
        // And the wait for code actions (ADR 0347, step 6).
        if ran
            && self.code_actions_wait
            && !self.not_input
            && self.keymaps.keyboard_quit == Some(id)
        {
            editor.request_server(oso_core::editor::ServerRequest::CancelCodeActions);
        }
        // And a list's changes whose files open (ADR 0368): with none, the host ignores it.
        if ran && !self.not_input && self.keymaps.keyboard_quit == Some(id) {
            editor.request_results(oso_core::editor::ResultsRequest::Cancel);
        }
        // And an Xcode project being bound (ADR 0346, step 6).
        if ran && self.binding_waits && !self.not_input && self.keymaps.keyboard_quit == Some(id) {
            use oso_core::editor::{ServerRequest, XcodeRequest};
            editor.request_server(ServerRequest::Xcode(XcodeRequest::Stop));
        }
        // And a preview's drawing (ADR 0360, step 5).
        if ran && !self.not_input && self.keymaps.keyboard_quit == Some(id) {
            editor.stop_preview();
        }
    }

    /// Whether command `id` was the person's typing of a character: not an agent's, nor what
    /// the host runs as no input.
    pub(super) fn persons_typing(&self, editor: &Editor, id: CommandId) -> bool {
        !self.not_input && !editor.runs_for_agent() && self.keymaps.self_insert == Some(id)
    }

    /// Whether a rename waits for its server or its preview, which `C-g` then stops (ADR 0138,
    /// step 14): the host's to say, after each change.
    pub fn set_rename_waits(&mut self, waits: bool) {
        self.rename_waits = waits;
    }

    /// Whether a format waits for its server, which `C-g` then stops (ADR 0192, step 5): the
    /// host's to say, after each change.
    pub fn set_format_waits(&mut self, waits: bool) {
        self.format_waits = waits;
    }

    /// Whether code actions are waited for, which `C-g` then stops (ADR 0347, step 6): the host's
    /// to say, after each event.
    pub fn set_code_actions_wait(&mut self, waits: bool) {
        self.code_actions_wait = waits;
    }

    /// Whether an Xcode project is being bound, which `C-g` then stops (ADR 0346, step 6): the
    /// host's to say, after each event.
    pub fn set_binding_waits(&mut self, waits: bool) {
        self.binding_waits = waits;
    }

    /// Before command `id` runs: each layer it is not one of the commands of closes, and a
    /// command run apart closes `C-x TAB`'s and the popup.
    pub(super) fn close_transient_layers(&self, editor: &mut Editor, id: CommandId, step: Step) {
        // A zoom changes how all of them read, and closes none (ADR 0324).
        if self.keymaps.zooms.contains(&id) {
            return;
        }
        // `C-x TAB`'s keys' edits join, so its commands keep it open.
        if step == Step::Apart || !self.keymaps.rigid_commands.contains(&id) {
            editor.set_indent_rigidly_layer(false);
        }
        // A preview goes in for the person's command not the popup's own, and goes away for
        // anything else's (ADR 0238).
        let own = step != Step::Apart && self.keymaps.popup_commands[1].contains(&id);
        if editor.completion_preview().is_some() && !own {
            if self.not_input || editor.runs_for_agent() {
                editor.close_completion_popup();
            } else {
                editor.commit_completion_preview();
            }
        }
        if editor.completion_popup().is_some()
            && (step == Step::Apart || !self.keymaps.popup_commands[0].contains(&id))
        {
            editor.close_completion_popup();
        }
        // A description put away goes too.
        if !self.keymaps.hover_commands.contains(&id) {
            editor.close_hover();
        }
    }
}
