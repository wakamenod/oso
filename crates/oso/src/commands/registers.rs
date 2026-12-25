//! Registers (ADR 0288): text and places kept under one character, read in a prompt as
//! `zap-to-char` reads it, and the list of them. What a register holds, how its place follows
//! edits and what is refused are the editor's.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned
//! state and does not know its keys.
//!
//! Text works on every cursor of the selected window (ADR 0007), as a kill and a yank do;
//! a place is the primary cursor's. Window and frame registers are not kept: their commands
//! only say so.

use std::ops::Range;

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Prefix, Reach};
use oso_core::kill::Direction;

use super::help::show_internal;
use super::not_in_prompt;

/// The name of the buffer that lists the registers.
const REGISTERS: &str = "*Registers*";

/// What a register command says with no mark to make a region with.
const NO_MARK: &str = "The mark is not set now, so there is no region";

/// The commands of registers.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "copy-to-register",
        doc: "Copy the region at every cursor to a register named by a character read in a prompt.\n\nWith the region hidden, it copies from each cursor to its mark. With a prefix argument, the region is deleted too, in one undo step. Each cursor's text is kept apart, and `insert-register` puts each back at its cursor if there are as many. Nothing goes to the kill ring. Text in a buffer that may hold secrets is never copied to a register.",
        args: ArgSpec::CountAndChar {
            prompt: "Copy to register:",
        },
        reach: Reach::Change,
        run: copy_to_register,
        state: None,
    },
    Command {
        name: "append-to-register",
        doc: "Add the region at every cursor to the end of a register's text, the register named by a character read in a prompt.\n\nEach cursor's text goes to its own piece if the register holds as many; otherwise both are joined with line breaks. An empty register gets the text. With a prefix argument, the region is deleted too. Otherwise as `copy-to-register`.",
        args: ArgSpec::CountAndChar {
            prompt: "Append to register:",
        },
        reach: Reach::Change,
        run: append_to_register,
        state: None,
    },
    Command {
        name: "prepend-to-register",
        doc: "Add the region at every cursor to the start of a register's text, the register named by a character read in a prompt.\n\nOtherwise as `append-to-register`.",
        args: ArgSpec::CountAndChar {
            prompt: "Prepend to register:",
        },
        reach: Reach::Change,
        run: prepend_to_register,
        state: None,
    },
    Command {
        name: "insert-register",
        doc: "Insert the text of a register, named by a character read in a prompt, at every cursor.\n\nEach cursor gets its own piece of text copied with as many cursors, and otherwise all of it joined with line breaks. The mark goes before the text and the cursor after it; with a prefix argument, the other way round. A shown region is replaced.",
        args: ArgSpec::CountAndChar {
            prompt: "Insert register:",
        },
        reach: Reach::Person,
        run: insert_register,
        state: None,
    },
    Command {
        name: "point-to-register",
        doc: "Keep the buffer and the cursor's place in a register named by a character read in a prompt.\n\nThe place follows the buffer's edits. With several cursors, the primary one's is kept. A prefix argument, which in Emacs keeps the frames' layout, is refused: oso keeps no window or frame layout in registers.",
        args: ArgSpec::CountAndChar {
            prompt: "Point to register:",
        },
        reach: Reach::Look,
        run: point_to_register,
        state: None,
    },
    Command {
        name: "jump-to-register",
        doc: "Go to the place kept in a register named by a character read in a prompt.\n\nIts buffer shows in the selected window, with one cursor at the place, and the mark is pushed where the cursor was. Signal if the register holds text, or its buffer was killed.",
        args: ArgSpec::CountAndChar {
            prompt: "Jump to register:",
        },
        reach: Reach::Look,
        run: jump_to_register,
        state: None,
    },
    Command {
        name: "list-registers",
        doc: "List the registers in `*Registers*`, in another window.\n\nText shows its first line, and a place its buffer and line, or only its buffer if that may hold secrets. The agent channel cannot read `*Registers*`; `q` there quits it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: list_registers,
        state: None,
    },
    Command {
        name: "window-configuration-to-register",
        doc: "Say that oso keeps no window layout in registers.\n\nIn Emacs it keeps the frame's windows in a register.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: window_configuration_to_register,
        state: None,
    },
    Command {
        name: "frameset-to-register",
        doc: "Say that oso keeps no frames in registers.\n\nIn Emacs it keeps every frame and its windows in a register.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: frameset_to_register,
        state: None,
    },
];

fn copy_to_register(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    copy(ctx, &args, None)
}

fn append_to_register(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    copy(ctx, &args, Some(Direction::Forward))
}

fn prepend_to_register(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    copy(ctx, &args, Some(Direction::Backward))
}

/// Copies the region at every cursor, or from each cursor to its mark, to the register read,
/// added to its text as `add` says, and deletes it with a prefix argument.
fn copy(ctx: &mut Ctx<'_>, args: &Args, add: Option<Direction>) -> Result<(), CommandError> {
    let Some(name) = ctx.char_answer() else {
        return Ok(());
    };
    let set = &ctx.editor.window().selections;
    if set.iter().any(|selection| selection.mark.is_none()) {
        return Err(CommandError::new(NO_MARK));
    }
    let ranges: Vec<Range<usize>> = set.iter().map(|selection| selection.range()).collect();
    let shown = set.mark_active().is_active();
    let delete = args.raw().is_some();
    let copied = ctx.editor.copy_to_register(name, ranges, add, delete);
    if shown || (delete && copied.is_ok()) {
        ctx.request_redraw();
    }
    copied.map_err(|error| CommandError::new(error.to_string()))
}

fn insert_register(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let Some(name) = ctx.char_answer() else {
        return Ok(());
    };
    let cursor_at_start = args.raw().is_some();
    ctx.editor
        .insert_register(name, cursor_at_start)
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn point_to_register(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    let Some(name) = ctx.char_answer() else {
        return Ok(());
    };
    if matches!(args.raw(), Some(Prefix::Universal(_))) {
        return frameset_to_register(ctx, args);
    }
    ctx.editor
        .point_to_register(name)
        .map_err(|error| CommandError::new(error.to_string()))
}

fn jump_to_register(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    let Some(name) = ctx.char_answer() else {
        return Ok(());
    };
    ctx.editor
        .jump_to_register(name)
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn list_registers(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    let text = ctx.editor.registers_listing();
    let mut kept = ctx.editor.registers_buffer();
    // Text copied from a buffer withheld from the agent may be listed.
    let shown = show_internal(ctx.editor, &mut kept, (REGISTERS, &text), true, false);
    ctx.editor.keep_registers_buffer(kept);
    if shown.is_none() {
        return Err(CommandError::failed("The registers could not be listed"));
    }
    ctx.request_redraw();
    Ok(())
}

fn window_configuration_to_register(_: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    Err(CommandError::new("oso keeps no window layout in registers"))
}

fn frameset_to_register(_: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    Err(CommandError::new("oso keeps no frames in registers"))
}
