//! Commands that split, delete, select and resize the tiled windows (ADR 0112), and undo and
//! redo a change of their layout (ADR 0280). They change no text or file, and each refuses inside a prompt, whose window is not in the tree. An agent runs none of them while a native session's request is in
//! sight (ADR 0182).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::frame::{Side, Way};

use super::not_in_prompt;

/// The window commands. All are `Look`: none edits text or a file, and the person can undo
/// any of them with keys (ADR 0112).
pub const COMMANDS: &[Command] = &[
    Command {
        name: "split-window-below",
        doc: "Split the selected window into two windows, one above the other, and select the new one below.\n\nThe new window shows the same buffer from the same place, with the primary cursor and its mark. Unlike Emacs's default, the new window is selected. In the browser area, the new window is the area's too, and shows only pages.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: split_window_below,
        state: None,
    },
    Command {
        name: "split-window-right",
        doc: "Split the selected window into two side-by-side windows, and select the new one at the right.\n\nThe new window shows the same buffer from the same place, with the primary cursor and its mark. Unlike Emacs's default, the new window is selected. In the browser area, the new window is the area's too, and shows only pages.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: split_window_right,
        state: None,
    },
    Command {
        name: "split-window-below-and-select",
        doc: "Split the selected window into two windows, one above the other, and select the new one below.\n\nAs split-window-below, which selects the new window too; kept for configurations that name it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: split_window_below_and_select,
        state: None,
    },
    Command {
        name: "split-window-right-and-select",
        doc: "Split the selected window into two side-by-side windows, and select the new one at the right.\n\nAs split-window-right, which selects the new window too; kept for configurations that name it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: split_window_right_and_select,
        state: None,
    },
    Command {
        name: "delete-window",
        doc: "Delete the selected window.\n\nIts space goes to a neighbour, and the window selected before it is selected again. The buffer it showed stays.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: delete_window,
        state: None,
    },
    Command {
        name: "delete-other-windows",
        doc: "Make the selected window fill the frame, deleting every other window.\n\nThe browser area stays. In the browser area, it makes the window the area's only one, and leaves the other windows alone.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: delete_other_windows,
        state: None,
    },
    Command {
        name: "other-window",
        doc: "Select another window, N windows on in cyclic order.\n\nWindows are ordered left to right, top to bottom. A negative N goes back. A session's conversation and what is docked under it, such as its composer, are one window here, entered at the composer if it shows; where it is the only window, these are what is gone through.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: other_window,
        state: None,
    },
    Command {
        name: "balance-windows",
        doc: "Make the windows side by side the same width, and those stacked the same height.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: balance_windows,
        state: None,
    },
    Command {
        name: "enlarge-window",
        doc: "Make the selected window N rows taller.\n\nThe rows come from the windows below it, or above it. A negative N makes it shorter.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: enlarge_window,
        state: None,
    },
    Command {
        name: "shrink-window",
        doc: "Make the selected window N rows shorter.\n\nThe rows go to the window below it, or above it. A negative N makes it taller.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: shrink_window,
        state: None,
    },
    Command {
        name: "enlarge-window-horizontally",
        doc: "Make the selected window N columns wider.\n\nThe columns come from the windows at its right, or at its left. A negative N makes it narrower. In the browser area, a window beside another of the area's widens among them, and one across the area's width widens the area.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: enlarge_window_horizontally,
        state: None,
    },
    Command {
        name: "shrink-window-horizontally",
        doc: "Make the selected window N columns narrower.\n\nThe columns go to the window at its right, or at its left. A negative N makes it wider. In the browser area, a window beside another of the area's narrows among them, and one across the area's width narrows the area.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: shrink_window_horizontally,
        state: None,
    },
    Command {
        name: "windmove-left",
        doc: "Select the window to the left of the selected one, beside the cursor's row.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: windmove_left,
        state: None,
    },
    Command {
        name: "windmove-right",
        doc: "Select the window to the right of the selected one, beside the cursor's row.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: windmove_right,
        state: None,
    },
    Command {
        name: "windmove-up",
        doc: "Select the window above the selected one, over the cursor's column.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: windmove_up,
        state: None,
    },
    Command {
        name: "windmove-down",
        doc: "Select the window below the selected one, under the cursor's column.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: windmove_down,
        state: None,
    },
    Command {
        name: "windmove-swap-states-left",
        doc: "Swap the selected window with the window to the left of it, and keep the selection on the selected window's buffer.\n\nEach window takes the other's place with its buffer, cursors, view and history; the places keep their sizes. As Emacs's windmove-swap-states-left. From a session's composer or conversation, the whole session is swapped. Refused for the Spaces side window, a review's paired panes, and between the browser area and the other windows; two of the area's trade places in it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: windmove_swap_states_left,
        state: None,
    },
    Command {
        name: "windmove-swap-states-right",
        doc: "Swap the selected window with the window to the right of it, and keep the selection on the selected window's buffer.\n\nEach window takes the other's place with its buffer, cursors, view and history; the places keep their sizes. As Emacs's windmove-swap-states-right. From a session's composer or conversation, the whole session is swapped. Refused for the Spaces side window, a review's paired panes, and between the browser area and the other windows; two of the area's trade places in it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: windmove_swap_states_right,
        state: None,
    },
    Command {
        name: "windmove-swap-states-up",
        doc: "Swap the selected window with the window above it, and keep the selection on the selected window's buffer.\n\nEach window takes the other's place with its buffer, cursors, view and history; the places keep their sizes. As Emacs's windmove-swap-states-up. From a session's composer or conversation, the whole session is swapped. Refused for the Spaces side window, a review's paired panes, and between the browser area and the other windows; two of the area's trade places in it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: windmove_swap_states_up,
        state: None,
    },
    Command {
        name: "windmove-swap-states-down",
        doc: "Swap the selected window with the window below it, and keep the selection on the selected window's buffer.\n\nEach window takes the other's place with its buffer, cursors, view and history; the places keep their sizes. As Emacs's windmove-swap-states-down. From a session's composer or conversation, the whole session is swapped. Refused for the Spaces side window, a review's paired panes, and between the browser area and the other windows; two of the area's trade places in it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: windmove_swap_states_down,
        state: None,
    },
    Command {
        name: "winner-undo",
        doc: "Go back to the window layout before the last change, a step for each repeat.\n\nA layout is how the windows are split, their sizes and the buffer each shows; each space, a zoom and the review layout keep their own. Windows that were deleted come back with their cursors and places; one on a buffer killed since stays out. As Emacs's winner-undo.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: winner_undo,
        state: None,
    },
    Command {
        name: "winner-redo",
        doc: "Cancel the winner-undo just before, putting back the window layout from before it.\n\nOnly straight after winner-undo: after any other command, winner-undo goes back to that layout instead. As Emacs's winner-redo.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: winner_redo,
        state: None,
    },
];

/// Splits the selected window, inside the browser area while one of its windows is selected
/// (ADR 0234, 2026-12-07).
fn split(ctx: &mut Ctx<'_>, way: Way, select: bool) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    let split = if ctx.editor.area_selected() {
        ctx.editor.split_area_window(way, select)
    } else {
        ctx.editor.split_window(way, select)
    };
    split.map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

/// The new window is selected, as the author's own Emacs has it, unlike Emacs's default
/// (ADR 0112).
fn split_window_below(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    split(ctx, Way::Down, true)
}

fn split_window_right(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    split(ctx, Way::Across, true)
}

fn split_window_below_and_select(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    split(ctx, Way::Down, true)
}

fn split_window_right_and_select(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    split(ctx, Way::Across, true)
}

fn delete_window(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    ctx.editor
        .delete_window()
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn delete_other_windows(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    // In the browser area, the area's only window; the tree is left alone (ADR 0234).
    let deleted = if ctx.editor.area_selected() {
        ctx.editor.delete_other_area_windows()
    } else {
        ctx.editor.delete_other_windows()
    };
    if deleted {
        ctx.request_redraw();
    }
    Ok(())
}

/// Runs `select`, and draws a frame if the selected window changed.
fn selecting(
    ctx: &mut Ctx<'_>,
    select: impl FnOnce(&mut Ctx<'_>) -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    let before = ctx.editor.window().id();
    select(ctx)?;
    if ctx.editor.window().id() != before {
        ctx.request_redraw();
    }
    Ok(())
}

fn other_window(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    selecting(ctx, |ctx| {
        ctx.editor.other_window(args.count());
        Ok(())
    })
}

fn balance_windows(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    if ctx.editor.balance_windows() {
        ctx.request_redraw();
    }
    Ok(())
}

/// Resizes the selected window by `cells` along `way`.
fn resize(ctx: &mut Ctx<'_>, way: Way, cells: isize) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    if cells == 0 {
        return Ok(());
    }
    ctx.editor
        .resize_window(way, cells)
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn enlarge_window(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    resize(ctx, Way::Down, args.count())
}

fn shrink_window(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    resize(ctx, Way::Down, args.count().saturating_neg())
}

fn enlarge_window_horizontally(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    resize(ctx, Way::Across, args.count())
}

fn shrink_window_horizontally(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    resize(ctx, Way::Across, args.count().saturating_neg())
}

fn windmove(ctx: &mut Ctx<'_>, side: Side) -> Result<(), CommandError> {
    selecting(ctx, |ctx| {
        ctx.editor
            .windmove(side)
            .map_err(|error| CommandError::new(error.to_string()))
    })
}

fn windmove_left(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    windmove(ctx, Side::Left)
}

fn windmove_right(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    windmove(ctx, Side::Right)
}

fn windmove_up(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    windmove(ctx, Side::Up)
}

fn windmove_down(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    windmove(ctx, Side::Down)
}

/// What Emacs's `windmove-swap-states-*` say from the minibuffer (ADR 0235).
const NO_SWAP_IN_PROMPT: &str = "Can't swap window with the minibuffer";

fn windmove_swap_states(ctx: &mut Ctx<'_>, side: Side) -> Result<(), CommandError> {
    if ctx.editor.prompt().is_some() {
        return Err(CommandError::new(NO_SWAP_IN_PROMPT));
    }
    ctx.editor
        .windmove_swap_states(side)
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn windmove_swap_states_left(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    windmove_swap_states(ctx, Side::Left)
}

fn windmove_swap_states_right(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    windmove_swap_states(ctx, Side::Right)
}

fn windmove_swap_states_up(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    windmove_swap_states(ctx, Side::Up)
}

fn windmove_swap_states_down(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    windmove_swap_states(ctx, Side::Down)
}

/// `winner-undo` (ADR 0280): says how far back it is, as Emacs's does.
fn winner_undo(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    let (back, of) = ctx
        .editor
        .winner_undo()
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.editor.done(format!("Winner undo ({back} / {of})"));
    ctx.request_redraw();
    Ok(())
}

/// `winner-redo` (ADR 0280).
fn winner_redo(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    ctx.editor
        .winner_redo()
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.editor.done("Winner undid undo");
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
