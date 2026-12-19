//! Commands that scroll the selected window by screens or lines, moving
//! cursors that would leave it, and that recenter it (ADR 0040, ADR 0058); that do the same
//! to the next window in `C-x o`'s order, and move its cursors to its buffer's ends; and that
//! scroll the selected window sideways (ADR 0190).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Prefix, Reach};
use oso_core::display_map::DisplayPoint;
use oso_core::motion;
use oso_core::sum_tree::Bias;
use oso_core::window::{Recenter, WindowId};

/// The scrolling commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "scroll-up-command",
        doc: "Scroll the text up by a screen, keeping 2 lines of context.\n\nWith a numeric argument N, scroll N lines (down if N is negative), and with `C-u -` alone a screen down. Point moves to the top line if it would leave the window. When the end of the buffer cannot scroll further up, signal \"End of buffer\".",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: scroll_up_command,
        state: None,
    },
    Command {
        name: "scroll-down-command",
        doc: "Scroll the text down by a screen, keeping 2 lines of context.\n\nWith a numeric argument N, scroll N lines (up if N is negative), and with `C-u -` alone a screen up. Point moves to the bottom line if it would leave the window. At the start of the buffer, signal \"Beginning of buffer\".",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: scroll_down_command,
        state: None,
    },
    Command {
        name: "recenter-top-bottom",
        doc: "Scroll so that point's line is in the middle of the window; repeated, at the top, then the bottom, then round again.\n\nWith a numeric argument N, put it on line N of the window, counting from the bottom if N is negative. With a plain `C-u`, in the middle.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: recenter_top_bottom,
        state: None,
    },
    Command {
        name: "scroll-up-line",
        doc: "Scroll the text up by N lines, 1 with no argument (down if N is negative).\n\nSee `scroll-up-command`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: scroll_up_line,
        state: None,
    },
    Command {
        name: "scroll-down-line",
        doc: "Scroll the text down by N lines, 1 with no argument (up if N is negative).\n\nSee `scroll-down-command`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: scroll_down_line,
        state: None,
    },
    Command {
        name: "scroll-other-window",
        doc: "Scroll the next window up by a screen, as `scroll-up-command` scrolls the selected one.\n\nThe next window is the one `other-window` would select. With a numeric argument N, scroll N lines (down if N is negative), and with `C-u -` alone a screen down. Its cursors move into view. With only one window, signal \"No other window to scroll\".",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: scroll_other_window,
        state: None,
    },
    Command {
        name: "scroll-other-window-down",
        doc: "Scroll the next window down by a screen, as `scroll-down-command` scrolls the selected one.\n\nSee `scroll-other-window`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: scroll_other_window_down,
        state: None,
    },
    Command {
        name: "beginning-of-buffer-other-window",
        doc: "Move the next window's point to the beginning of its buffer, and its line to the window's middle.\n\nThe mark is set where its cursors were, as `beginning-of-buffer` sets it. With a numeric argument N, move to the line after N/10 of the way from the beginning. See `scroll-other-window`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: beginning_of_buffer_other_window,
        state: None,
    },
    Command {
        name: "end-of-buffer-other-window",
        doc: "Move the next window's point to the end of its buffer, and its line to the window's middle.\n\nThe mark is set where its cursors were, as `end-of-buffer` sets it. With a numeric argument N, move to the line after N/10 of the way from the end. See `scroll-other-window`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: end_of_buffer_other_window,
        state: None,
    },
    Command {
        name: "recenter-other-window",
        doc: "Recenter the next window, as `recenter-top-bottom` recenters the selected one.\n\nRepeated, its point's line goes to the middle, the top, then the bottom. See `scroll-other-window`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: recenter_other_window,
        state: None,
    },
    Command {
        name: "scroll-left",
        doc: "Scroll the text left by the window's width less 2 columns, to show what is further right on long lines.\n\nWith a numeric argument N, scroll N columns (right if N is negative). It goes no further than shows the end of the widest row in view. Cursors move into view; one on a line too short to reach it goes to its line's end. Nothing scrolls while the buffer wraps.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: scroll_left,
        state: None,
    },
    Command {
        name: "scroll-right",
        doc: "Scroll the text right by the window's width less 2 columns, back toward the start of lines.\n\nWith a numeric argument N, scroll N columns (left if N is negative). See `scroll-left`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: scroll_right,
        state: None,
    },
];

/// Scrolls the selected window by `lines` (the text up, toward the end, if
/// positive), as Emacs's `scroll-up` does. Cursors that would leave the
/// window move to the start of its nearest row. With Shift, that selects, as a
/// motion does (ADR 0071).
fn scroll(ctx: &mut Ctx<'_>, lines: isize) -> Result<(), CommandError> {
    super::mark::shift_select(ctx);
    let moved =
        (ctx.editor.scroll_lines(lines)).map_err(|edge| CommandError::new(edge.message()))?;
    if moved {
        ctx.request_redraw();
    }
    Ok(())
}

/// What a screen command scrolls by: the numeric argument's lines, or a screen, less the
/// context lines, toward the end if `true`. `C-u -` alone is a screen the other way, as in Emacs.
#[derive(Clone, Copy)]
enum By {
    Screen(bool),
    Lines(isize),
}

impl By {
    /// The other way.
    fn back(self) -> Self {
        match self {
            Self::Screen(forward) => Self::Screen(!forward),
            Self::Lines(lines) => Self::Lines(lines.saturating_neg()),
        }
    }
}

/// What a screen command with `args` scrolls by, toward the end.
fn screen_or_count(args: Args) -> By {
    match args.raw() {
        None => By::Screen(true),
        Some(Prefix::Negative) => By::Screen(false),
        Some(prefix) => By::Lines(prefix.value()),
    }
}

/// Scrolls the selected window, or `other`, by `by`, as [`scroll`] does; a screen is in pixels
/// where its rows have blocks among them (ADR 0246).
fn scroll_by(ctx: &mut Ctx<'_>, other: Option<WindowId>, by: By) -> Result<(), CommandError> {
    if other.is_none() {
        super::mark::shift_select(ctx);
    }
    let moved = match (other, by) {
        (None, By::Screen(forward)) => ctx.editor.scroll_screen(forward),
        (None, By::Lines(lines)) => ctx.editor.scroll_lines(lines),
        (Some(id), By::Screen(forward)) => ctx.editor.scroll_screen_of(id, forward),
        (Some(id), By::Lines(lines)) => ctx.editor.scroll_lines_of(id, lines),
    }
    .map_err(|edge| CommandError::new(edge.message()))?;
    if moved {
        ctx.request_redraw();
    }
    Ok(())
}

fn scroll_up_command(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    scroll_by(ctx, None, screen_or_count(args))
}

fn scroll_down_command(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    scroll_by(ctx, None, screen_or_count(args).back())
}

/// Where `C-l` puts point's line: the middle, then the top and the bottom on repeats, or the
/// row the argument gives; the middle with a plain `C-u`.
fn recenter_target(ctx: &Ctx<'_>, args: Args) -> Recenter {
    match args.raw() {
        None => match ctx.repeats() % 3 {
            0 => Recenter::Middle,
            1 => Recenter::Line(0),
            _ => Recenter::Line(-1),
        },
        Some(Prefix::Universal(_)) => Recenter::Middle,
        Some(prefix) => Recenter::Line(prefix.value()),
    }
}

fn recenter_top_bottom(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let target = recenter_target(ctx, args);
    if ctx.editor.recenter(target) {
        ctx.request_redraw();
    }
    Ok(())
}

fn scroll_up_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    scroll(ctx, args.count())
}

fn scroll_down_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    scroll(ctx, args.count().saturating_neg())
}

/// The window `C-x o` would select, which the `-other-window` commands act on.
fn other_window(ctx: &Ctx<'_>) -> Result<WindowId, CommandError> {
    (ctx.editor.next_window()).ok_or_else(|| CommandError::new("No other window to scroll"))
}

/// Scrolls the next window as [`scroll`] does the selected one: its own screen with no
/// argument.
fn scroll_other(ctx: &mut Ctx<'_>, args: Args, down: bool) -> Result<(), CommandError> {
    let id = other_window(ctx)?;
    let by = screen_or_count(args);
    scroll_by(ctx, Some(id), if down { by.back() } else { by })
}

fn scroll_other_window(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    scroll_other(ctx, args, false)
}

fn scroll_other_window_down(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    scroll_other(ctx, args, true)
}

/// Moves every cursor of the next window to the offset `target` gives from its buffer's
/// length, as `M-<` and `M->` do in the selected one: the mark where they were first, not
/// with a plain `C-u` nor while its region shows. Then its point's line goes to the
/// window's middle, as in Emacs.
fn jump_other(
    ctx: &mut Ctx<'_>,
    args: Args,
    target: impl Fn(&oso_core::display_map::DisplaySnapshot, usize) -> usize,
) -> Result<(), CommandError> {
    let id = other_window(ctx)?;
    let Some((window, buffer)) = ctx.editor.window_mut_of(id) else {
        return Ok(());
    };
    let display = buffer.display();
    let selections = &mut window.selections;
    let keep = matches!(args.raw(), Some(Prefix::Universal(_)));
    let mark = !keep && !selections.mark_active().is_active();
    if mark {
        selections.push_marks();
    }
    let to = target(&display, motion::buffer_end(&display));
    let update = selections.update(|selection| {
        selection.move_to(to);
        Ok::<(), ()>(())
    });
    if mark {
        ctx.editor.message("Mark set");
    }
    let recentered = ctx.editor.recenter_of(id, Recenter::Middle);
    if update.changed || recentered || mark {
        ctx.request_redraw();
    }
    Ok(())
}

fn beginning_of_buffer_other_window(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    jump_other(ctx, args, |display, len| match args.prefix() {
        None => 0,
        Some(n) => motion::line_after_fraction(display, len, super::motion::tenths(n)),
    })
}

fn end_of_buffer_other_window(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    jump_other(ctx, args, |display, len| match args.prefix() {
        None => len,
        Some(n) => motion::line_after_fraction(display, len, 10 - super::motion::tenths(n)),
    })
}

fn recenter_other_window(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let id = other_window(ctx)?;
    let target = recenter_target(ctx, args);
    if ctx.editor.recenter_of(id, target) {
        ctx.request_redraw();
    }
    Ok(())
}

/// The columns `C-x <` and `C-x >` scroll: the argument, or the window's width less 2.
fn width_or_count(ctx: &Ctx<'_>, args: Args) -> isize {
    match args.raw() {
        None => {
            let columns = ctx.editor.window().size().columns.saturating_sub(2).max(1);
            isize::try_from(columns).unwrap_or(isize::MAX)
        }
        Some(prefix) => prefix.value(),
    }
}

/// Scrolls the selected window sideways by `columns` (toward the ends of lines if positive),
/// as the sideways wheel does, and moves each cursor that left the view to its nearest
/// column in view, or its line's end on a line too short to reach it, from where the view
/// comes back for the primary cursor (ADR 0190). With Shift, that selects. Nothing while the
/// buffer wraps.
fn scroll_sideways(ctx: &mut Ctx<'_>, columns: isize) -> Result<(), CommandError> {
    let id = ctx.editor.window().id();
    if !ctx.editor.scroll_view_sideways(id, columns) {
        return Ok(());
    }
    ctx.request_redraw();
    let window = ctx.editor.window();
    let (left, width) = (window.scroll().left, window.size().columns);
    let right = left.saturating_add(width).saturating_sub(1);
    super::motion::move_cursors(ctx, |display, s| {
        let point = display.offset_to_display_point(s.cursor);
        let (column, bias) = if point.column < left {
            (left, Bias::Right)
        } else if point.column > right {
            (right, Bias::Left)
        } else {
            return Ok(());
        };
        let mut at = display.display_point_to_offset(DisplayPoint::new(point.row, column), bias);
        // A wide character the right edge cuts would not show whole: the one before it does.
        let shown = display.offset_to_display_point(at);
        let cells = motion::cursor_cells(display, shown);
        if bias == Bias::Left && shown.column > left && shown.column + cells > right + 1 {
            let before = DisplayPoint::new(point.row, shown.column - 1);
            at = display.display_point_to_offset(before, Bias::Left);
        }
        s.move_to(at);
        Ok(())
    })
}

fn scroll_left(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let columns = width_or_count(ctx, args);
    scroll_sideways(ctx, columns)
}

fn scroll_right(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let columns = width_or_count(ctx, args);
    scroll_sideways(ctx, columns.saturating_neg())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{cursor, editor, run};
    use oso_core::command::{Args, Effects};

    #[test]
    fn screens_scroll_and_move_the_cursor_into_view() {
        let text: String = (0..30).map(|i| format!("{i:02}\n")).collect();
        let mut editor = editor(&text);
        let (result, effects) = run(&mut editor, "scroll-up-command", Args::NONE);
        assert!(result.is_ok() && effects.redraw);
        assert_eq!(editor.top_row(), 8);
        assert_eq!(cursor(&editor), 8 * 3, "start of the new top row");
        let _ = run(&mut editor, "scroll-up-command", Args::numeric(3));
        assert_eq!(editor.top_row(), 11);
        let _ = run(&mut editor, "scroll-down-command", Args::NONE);
        assert_eq!(editor.top_row(), 3);
        assert_eq!(cursor(&editor), 11 * 3, "still in view");
        let _ = run(&mut editor, "scroll-down-command", Args::NONE);
        assert_eq!(editor.top_row(), 0);
        assert_eq!(cursor(&editor), 9 * 3, "start of the new bottom row");
        assert_eq!(
            run(&mut editor, "scroll-down-command", Args::NONE),
            (Err("Beginning of buffer".into()), Effects::default())
        );
        assert_eq!(
            run(&mut editor, "scroll-up-command", Args::numeric(-1)).0,
            Err("Beginning of buffer".into()),
            "a negative count scrolls the other way"
        );
        for _ in 0..3 {
            let _ = run(&mut editor, "scroll-up-command", Args::NONE);
        }
        assert_eq!(editor.top_row(), 24);
        assert_eq!(
            run(&mut editor, "scroll-up-command", Args::NONE),
            (Err("End of buffer".into()), Effects::default())
        );
    }

    #[test]
    fn scroll_up_line_and_scroll_down_line_go_by_one_line() {
        let text: String = (0..30).map(|i| format!("{i:02}\n")).collect();
        let mut editor = editor(&text);
        let (result, effects) = run(&mut editor, "scroll-up-line", Args::NONE);
        assert!(result.is_ok() && effects.redraw);
        assert_eq!((editor.top_row(), cursor(&editor)), (1, 3));
        let _ = run(&mut editor, "scroll-up-line", Args::numeric(3));
        assert_eq!(editor.top_row(), 4);
        let _ = run(&mut editor, "scroll-down-line", Args::NONE);
        assert_eq!(editor.top_row(), 3);
        let _ = run(&mut editor, "scroll-down-line", Args::numeric(-1));
        assert_eq!(editor.top_row(), 4, "a negative count goes the other way");
        let _ = run(&mut editor, "scroll-down-line", Args::numeric(9));
        assert_eq!(editor.top_row(), 0);
        assert_eq!(
            run(&mut editor, "scroll-down-line", Args::NONE),
            (Err("Beginning of buffer".into()), Effects::default())
        );
        let _ = run(&mut editor, "scroll-up-line", Args::numeric(30));
        assert_eq!(
            run(&mut editor, "scroll-up-line", Args::NONE),
            (Err("End of buffer".into()), Effects::default())
        );
    }
}
