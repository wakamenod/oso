//! The commands of a float that shows a buffer (ADR 0193): closing it. `C-v`, `M-v`, `SPC` and
//! `DEL` scroll it with the window's own scrolling commands, as it is the selected window. And the
//! names of the commands that run in a float of text to read.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The buffer float's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "buffer-float-close",
        doc: "Close the float that shows a buffer, and nothing more.\n\nThe window it came from is selected again; its buffer stays, its owner's.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: close,
        state: None,
    },
    Command {
        name: "buffer-float-quit",
        doc: "Hide the region in the float that shows a buffer, or with none, close the float.\n\nAs `C-g` in a float of text to read, where a search or a jump under way ends first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: quit,
        state: None,
    },
];

/// The commands that select another window: from a float of text to read they close it, and go
/// from the window beneath (ADR 0193).
pub const WINDOW_MOVES: &[&str] = &[
    "other-window",
    "windmove-down",
    "windmove-left",
    "windmove-right",
    "windmove-up",
];

/// The commands that run in a float of text to read, besides its mode's own (ADR 0193): those that
/// move in its text, set and show the region, copy it, search and jump, and what they need. Any
/// other does nothing there.
pub const READS: &[&str] = &[
    // The float's own.
    "buffer-float-close",
    "buffer-float-quit",
    // Motion.
    "forward-char",
    "backward-char",
    "forward-word",
    "backward-word",
    "next-line",
    "previous-line",
    "move-beginning-of-line",
    "move-end-of-line",
    "mwim-beginning-of-code-or-line",
    "mwim-end-of-code-or-line",
    "beginning-of-buffer",
    "end-of-buffer",
    "goto-line",
    "consult-goto-line",
    "goto-char",
    "move-to-column",
    "set-goal-column",
    "move-to-window-line-top-bottom",
    "forward-paragraph",
    "backward-paragraph",
    "forward-sentence",
    "backward-sentence",
    "forward-page",
    "backward-page",
    "forward-sexp",
    "backward-sexp",
    "forward-list",
    "backward-list",
    "backward-up-list",
    "up-list",
    "down-list",
    // The view.
    "scroll-up-command",
    "scroll-down-command",
    "scroll-up-line",
    "scroll-down-line",
    "scroll-left",
    "scroll-right",
    "recenter-top-bottom",
    // The mark, the region and copying.
    "set-mark-command",
    "exchange-point-and-mark",
    "pop-to-mark-command",
    "consult-mark",
    "mark-whole-buffer",
    "mark-word",
    "mark-paragraph",
    "mark-page",
    "mark-sexp",
    "kill-ring-save",
    // Searches, and a search's own keys but those that make cursors or replace.
    "isearch-forward",
    "isearch-backward",
    "isearch-forward-regexp",
    "isearch-backward-regexp",
    "isearch-repeat-forward",
    "isearch-repeat-backward",
    "isearch-printing-char",
    "isearch-newline",
    "isearch-delete-char",
    "isearch-exit",
    "isearch-yank-word-or-char",
    "isearch-yank-kill",
    "isearch-yank-pop",
    "isearch-ring-retreat",
    "isearch-ring-advance",
    "isearch-toggle-case-fold",
    "isearch-toggle-regexp",
    "isearch-toggle-migemo",
    "consult-line",
    // Jumps.
    "avy-goto-char-timer",
    "avy-goto-line",
    "avy-goto-end-of-line",
    "avy-isearch",
    "avy-printing-char",
    "avy-delete-char",
    "avy-show-labels",
    // What a command is given, and `M-x`.
    "universal-argument",
    "digit-argument",
    "negative-argument",
    "execute-extended-command",
    "keyboard-quit",
    // The frame's text size, which no float keeps from its keys (ADR 0324).
    "text-scale-increase",
    "text-scale-decrease",
    "text-scale-reset",
];

fn close(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if ctx.editor.buffer_float().is_none() {
        return Err(CommandError::new("No float is open"));
    }
    ctx.editor.close_buffer_float();
    ctx.request_redraw();
    Ok(())
}

fn quit(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    if ctx.editor.buffer_float().is_some() && ctx.editor.deactivate_mark() {
        ctx.editor.echo_done("Quit");
        ctx.request_redraw();
        return Ok(());
    }
    close(ctx, args)
}

#[cfg(test)]
mod tests {
    use super::{READS, WINDOW_MOVES};
    use crate::commands::registry;

    #[test]
    fn every_name_is_a_command_s() {
        let registry = registry();
        for name in READS.iter().chain(WINDOW_MOVES) {
            assert!(registry.lookup(name).is_some(), "{name}");
        }
    }
}
