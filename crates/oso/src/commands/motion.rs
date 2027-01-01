//! Commands that move the cursors: by character, word and line, and to the ends of
//! lines and the buffer (ADR 0030, ADR 0040, ADR 0058).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.
//!
//! Motion commands move every cursor of the selected window (ADR 0007), and keep
//! their marks. `next-line` and `previous-line` go to the buffer's goal column while one is
//! set (`commands::point`, ADR 0190). With Shift they select, and `M-<` and `M->` set the mark where the
//! cursors were (ADR 0071). After each command the dispatcher scrolls the window to
//! keep its cursor in view (`Editor::follow_cursor`); `goto-line` and `consult-goto-line`
//! follow first as a jump does, centered on a line out of view (ADR 0317).

use oso_core::buffer::{Mode, PictureStep};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Prefix, Reach};
use oso_core::display_map::DisplaySnapshot;
use oso_core::editor::Editor;
use oso_core::motion::{self, Edge, MwimLines, WalkBudget};
use oso_core::selection::{Goal, Selection};
use oso_core::window::{Screen, WindowId};
use oso_core::word;

use super::budget_left;
use super::mark::shift_select;

/// The motion commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "goto-line",
        doc: "Move point to the start of line N, counting from 1.\n\nN is read in a prompt, or given as a numeric prefix argument. A line before the first goes to the first, and one past the last to the last. Every cursor goes there, and they become one.",
        args: ArgSpec::Number {
            prompt: "Go to line: ",
            history: "goto-line",
        },
        reach: Reach::Look,
        run: goto_line,
        state: None,
    },
    Command {
        name: "consult-goto-line",
        doc: "Move point to line N, or to `N:COLUMN`, showing it behind the prompt as it is typed.\n\nAs consult's `consult-goto-line`: the window behind the prompt shows the line typed, with line numbers, and moves nothing until `RET` (ADR 0233). A numeric prefix argument gives the line with no prompt. A line past the last goes to the last, and a column past the line's end to its end. Other text says \"Enter a number.\" and leaves the prompt open. Every cursor goes there, and they become one.",
        args: ArgSpec::Line {
            prompt: "Go to line: ",
            history: "consult-goto-line",
        },
        reach: Reach::Look,
        run: consult_goto_line,
        state: None,
    },
    Command {
        name: "forward-char",
        doc: "Move point N characters forward (backward if N is negative).\n\nA character is what the screen shows as one: a grapheme cluster such as `が` or an emoji sequence, a tab, a line break or an escape. At the end of the buffer, signal \"End of buffer\". A count that would read too much goes as far as it may and signals \"Count too large\".\n\nOn the line above several pictures in a native session's transcript, move to the next picture instead, and past the last one on from the line's end.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: forward_char,
        state: None,
    },
    Command {
        name: "backward-char",
        doc: "Move point N characters backward (forward if N is negative).\n\nCharacters are counted as in `forward-char`. At the start of the buffer, signal \"Beginning of buffer\".",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: backward_char,
        state: None,
    },
    Command {
        name: "forward-word",
        doc: "Move point to the end of the next word, N times (backward if N is negative).\n\nPoint passes what is not part of a word first. Words break where the script changes, but kanji followed by kana stays one word, and at camelCase boundaries. A very long run with no boundary stops partway, and the next key goes on. At the end of the buffer, stay there. A count that would read too much goes as far as it may and signals \"Count too large\".",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: forward_word,
        state: None,
    },
    Command {
        name: "backward-word",
        doc: "Move point to the start of the previous word, N times (forward if N is negative).\n\nSee `forward-word`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: backward_word,
        state: None,
    },
    Command {
        name: "next-line",
        doc: "Move point N lines down (up if N is negative), keeping the goal column.\n\nThe goal column, in display cells, is set by the first of consecutive line motions. Started at the end of a line, the motion stays at line ends. On the last line, move to the end of the buffer and signal \"End of buffer\".\n\nIn `*Spaces*`, move past a blank row, and stay on the first or the last row.\n\nOn the line above several pictures in a native session's transcript, move to the picture below first.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next_line,
        state: None,
    },
    Command {
        name: "previous-line",
        doc: "Move point N lines up (down if N is negative), keeping the goal column.\n\nSee `next-line`. On the first line, move to the start of the buffer and signal \"Beginning of buffer\".",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous_line,
        state: None,
    },
    Command {
        name: "move-beginning-of-line",
        doc: "Move point to the beginning of the line.\n\nWith N other than 1, move N - 1 lines down first.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: move_beginning_of_line,
        state: None,
    },
    Command {
        name: "move-end-of-line",
        doc: "Move point to the end of the line, before its line break.\n\nWith N other than 1, move N - 1 lines down first.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: move_end_of_line,
        state: None,
    },
    Command {
        name: "mwim-beginning-of-code-or-line",
        doc: "Move point to the first non-blank character of the line, or from there to the line's start.\n\nWith N other than 1, move N - 1 lines down first, and to the first non-blank character.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: mwim_beginning,
        state: None,
    },
    Command {
        name: "mwim-end-of-code-or-line",
        doc: "Move point to the end of the line's code, or from there to the line's end.\n\nThe code ends before trailing blanks, and before a comment that ends the line after code, as highlighting says.\n\nWith N other than 1, move N - 1 lines down first, and to the end of the code.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: mwim_end,
        state: None,
    },
    Command {
        name: "beginning-of-buffer",
        doc: "Move point to the beginning of the buffer.\n\nWith a numeric argument N, move to the line after N/10 of the way from the beginning.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: beginning_of_buffer,
        state: None,
    },
    Command {
        name: "end-of-buffer",
        doc: "Move point to the end of the buffer.\n\nWith a numeric argument N, move to the line after N/10 of the way from the end. In a session's composer, with point at the end of the draft already, show the end of the conversation, which its window follows again.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: end_of_buffer,
        state: None,
    },
    Command {
        name: "move-to-window-line-top-bottom",
        doc: "Move point to the start of the window's middle row; repeated, to its top row, then its bottom row, then round again.\n\nWith a numeric argument N, move to row N of the window, counting from 0 at the top, or from the bottom if N is negative: -1 is the last. A row past the text goes to the end of the buffer. Every cursor goes there, and they become one.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: move_to_window_line_top_bottom,
        state: None,
    },
];

/// Moves every cursor of the selected window with `motion`, selecting with Shift
/// (ADR 0071). Asks for a redraw if a cursor moved or the region hid, and fails
/// with the first buffer edge a cursor hit, after moving them all as far as they
/// go.
pub(super) fn move_cursors(
    ctx: &mut Ctx<'_>,
    motion: impl FnMut(&DisplaySnapshot, &mut Selection) -> Result<(), Edge>,
) -> Result<(), CommandError> {
    shift_select(ctx);
    move_selections(ctx, motion)
}

/// Moves every cursor as [`move_cursors`] does, with what Shift selects already done.
fn move_selections(
    ctx: &mut Ctx<'_>,
    mut motion: impl FnMut(&DisplaySnapshot, &mut Selection) -> Result<(), Edge>,
) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current_mut();
    let display = buffer.display();
    let update = window
        .selections
        .update(|selection| motion(&display, selection));
    if update.changed {
        ctx.request_redraw();
    }
    match update.error {
        Some(edge) => Err(CommandError::new(edge.message())),
        None => Ok(()),
    }
}

/// Moves every cursor by `n` clusters. A count that reads too much leaves them where
/// it got to and signals.
fn move_chars(ctx: &mut Ctx<'_>, n: isize) -> Result<(), CommandError> {
    let mut budget = WalkBudget::new();
    move_cursors(ctx, |display, s| {
        motion::move_clusters(display, s, n, &mut budget)
    })?;
    budget_left(budget)
}

/// Moves every cursor by `n` clusters, or on the label line of several pictures of a native
/// session's transcript, point by `n` pictures, and by clusters from the line's end or start with
/// what is left past them (ADR 0325).
fn move_chars_or_pictures(ctx: &mut Ctx<'_>, n: isize) -> Result<(), CommandError> {
    match among_pictures(ctx, PictureStep::Picture, n) {
        Some(0) => Ok(()),
        left => move_chars(ctx, left.unwrap_or(n)),
    }
}

/// Moves point `n` steps among the pictures of the grid whose label line it is on, and says how
/// many are left past them. `None` anywhere else, and with Shift, which selects text.
fn among_pictures(ctx: &mut Ctx<'_>, step: PictureStep, n: isize) -> Option<isize> {
    if ctx.shifted() {
        return None;
    }
    let left = ctx.editor.move_among_pictures(step, n)?;
    ctx.request_redraw();
    Some(left)
}

fn forward_char(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_chars_or_pictures(ctx, args.count())
}

fn backward_char(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_chars_or_pictures(ctx, args.count().saturating_neg())
}

/// Moves every cursor by `n` words. A count that reads too much leaves them where
/// it got to and signals. The buffer's edge does not, as in Emacs. A cursor that would stop
/// inside a fold goes to its edge, as Emacs's point adjustment takes it (ADR 0229, 5).
fn move_words(ctx: &mut Ctx<'_>, n: isize) -> Result<(), CommandError> {
    let mut budget = WalkBudget::for_cursors(ctx.editor.window().selections.len());
    move_cursors(ctx, |display, s| {
        let to = word::move_words(display, s.cursor, n, &mut budget);
        s.move_to(motion::out_of_folds(display, s.cursor, to));
        Ok(())
    })?;
    budget_left(budget)
}

fn forward_word(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_words(ctx, args.count())
}

fn backward_word(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_words(ctx, args.count().saturating_neg())
}

fn next_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_lines(ctx, args.count())
}

fn previous_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_lines(ctx, args.count().saturating_neg())
}

/// Moves every cursor `n` lines, to the buffer's goal column while `set-goal-column` has set
/// one (ADR 0190), and to each cursor's own goal otherwise. In an Org buffer whose markup
/// hides, the lines they reach show as typed once there, so they land by those lines as typed
/// (ADR 0244, 4). On the label line of several pictures of a native session's transcript, point
/// goes by rows of them first (ADR 0325). In `*Spaces*` it rests on no blank row.
fn move_lines(ctx: &mut Ctx<'_>, n: isize) -> Result<(), CommandError> {
    let n = match among_pictures(ctx, PictureStep::Row, n) {
        Some(0) => return Ok(()),
        left => left.unwrap_or(n),
    };
    let goal_column = ctx.editor.current().1.goal_column();
    let widths = ctx.editor.cell_widths();
    let rows = ctx.editor.current().1.mode() == Mode::Sessions;
    let step = move |display: &DisplaySnapshot, s: &mut Selection| {
        if let Some(column) = goal_column {
            s.goal = Some(Goal::Column(column));
        }
        let moved = motion::move_lines(display, s, n, widths);
        match rows && n != 0 {
            true => moved.and(past_blank_rows(display, s, n.signum(), widths)),
            false => moved,
        }
    };
    ctx.editor.show_landing_lines_as_typed(step);
    // In a table a cursor keeps to its column as it shows (ADR 0384).
    if let Some(shown) = ctx.editor.table_to_move_in(n) {
        return move_cursors(ctx, |_, s| step(&shown, s));
    }
    move_cursors(ctx, step)
}

/// Takes `s` on from a blank row of `*Spaces*`, where no key acts (ADR 0140), by `way`, one line
/// down or up; with no row further that way, as under the last, back to the nearest, and
/// reports the edge.
fn past_blank_rows(
    display: &DisplaySnapshot,
    s: &mut Selection,
    way: isize,
    widths: [u32; 2],
) -> Result<(), Edge> {
    let blank = |s: &Selection| {
        let row = display.offset_to_display_point(s.cursor).row;
        motion::line_start(display, row) == motion::line_end(display, row)
    };
    let mut met = Ok(());
    for way in [way, -way] {
        while blank(s) {
            if let Err(edge) = motion::move_lines(display, s, way, widths) {
                met = met.and(Err(edge));
                break;
            }
        }
    }
    met
}

fn move_beginning_of_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, |display, s| {
        motion::move_line_start(display, s, args.count());
        Ok(())
    })
}

fn move_end_of_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, |display, s| {
        motion::move_line_end(display, s, args.count());
        Ok(())
    })
}

/// Which lines `C-a` and `C-e` read in `mode`, as mwim reads them through its line functions
/// (ADR 0229, 5): Org's own take a folded heading's display line as its line; elsewhere
/// Emacs's read buffer lines, hidden text and all.
fn mwim_lines(mode: Mode) -> MwimLines {
    match mode {
        Mode::Org => MwimLines::Display,
        _ => MwimLines::Buffer,
    }
}

fn mwim_beginning(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let mut budget = WalkBudget::new();
    let lines = mwim_lines(ctx.editor.current().1.mode());
    move_cursors(ctx, |display, s| {
        motion::toggle_line_start(display, s, args.count(), lines, &mut budget);
        Ok(())
    })?;
    budget_left(budget)
}

fn mwim_end(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let mut budget = WalkBudget::new();
    // O(1): the runs are shared. None while font-lock is off, or for a buffer that may hold
    // secrets: then the code ends where the text does (ADR 0111).
    let highlights = ctx.editor.current().1.highlights().cloned();
    let lines = mwim_lines(ctx.editor.current().1.mode());
    move_cursors(ctx, |display, s| {
        let count = args.count();
        motion::toggle_line_end(display, s, count, lines, highlights.as_ref(), &mut budget);
        Ok(())
    })?;
    budget_left(budget)
}

/// `n` tenths, clamped to 0 to 10.
pub(super) fn tenths(n: isize) -> usize {
    n.clamp(0, 10) as usize
}

fn goto_line(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // A numeric prefix argument comes as the answer too: the dispatcher reads none then.
    let Some(line) = ctx.number() else {
        return Err(CommandError::new("goto-line needs a line number"));
    };
    let text = ctx.editor.current().1.text();
    let last = text.line_count() - 1;
    let row = usize::try_from(line.saturating_sub(1))
        .unwrap_or(0)
        .min(last);
    let offset = text.line_start(row);
    // As `M-<` does: the mark where the cursors were, so that `C-u C-SPC` comes back.
    jump(ctx, Args::NONE, |_, _| offset)?;
    // A jump to a place: a line out of view lands in the middle (ADR 0317).
    ctx.editor.follow_jump(false);
    Ok(())
}

fn consult_goto_line(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // A numeric prefix argument comes as the answer too: one before the first line goes there.
    let typed = ctx.answer().unwrap_or_default();
    let offset = (ctx.editor.typed_line_offset(typed)).or_else(|| ctx.number().map(|_| 0));
    let Some(offset) = offset else {
        return Err(CommandError::new("Enter a number."));
    };
    // As `goto-line`: the mark where the cursors were. A column inside a cluster, as after `e`
    // in `é` typed as two characters, goes to its start.
    jump(ctx, Args::NONE, |display, _| {
        motion::cluster_start(display, offset)
    })?;
    // As `goto-line`, a line out of view lands in the middle (ADR 0317).
    ctx.editor.follow_jump(false);
    Ok(())
}

/// Moves every cursor to the offset `target` gives, from the buffer's length, as
/// Emacs's `M-<` and `M->` do. First, what Shift selects, then the mark where the
/// cursors are, so that `C-u C-SPC` comes back: not with a plain `C-u`, nor while the
/// region shows, which the jump then extends.
fn jump(
    ctx: &mut Ctx<'_>,
    args: Args,
    target: impl Fn(&DisplaySnapshot, usize) -> usize,
) -> Result<(), CommandError> {
    shift_select(ctx);
    let selections = &mut ctx.editor.current_mut().0.selections;
    let keep = matches!(args.raw(), Some(Prefix::Universal(_)));
    if !keep && !selections.mark_active().is_active() {
        selections.push_marks();
        ctx.editor.done("Mark set");
    }
    move_selections(ctx, |display, s| {
        s.move_to(target(display, motion::buffer_end(display)));
        Ok(())
    })
}

fn beginning_of_buffer(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    jump(ctx, args, |display, len| match args.prefix() {
        None => 0,
        Some(n) => motion::line_after_fraction(display, len, tenths(n)),
    })
}

fn end_of_buffer(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    if args.raw().is_none()
        && let Some(conversation) = past_the_draft(ctx.editor)
    {
        // As the wheel does, so that the window follows the end again.
        let rows = ctx.editor.rows_past(conversation, 0);
        ctx.editor
            .scroll_view(conversation, isize::try_from(rows).unwrap_or(isize::MAX));
        ctx.request_redraw();
        return Ok(());
    }
    jump(ctx, args, |display, len| match args.prefix() {
        None => len,
        Some(n) => motion::line_after_fraction(display, len, 10 - tenths(n)),
    })
}

/// The window of the conversation whose composer is selected with point at its draft's end already, where
/// `M->` has nothing to go to in the draft (ADR 0308, "Called and put away, as amended").
fn past_the_draft(editor: &Editor) -> Option<WindowId> {
    let (window, buffer) = editor.current();
    let selections = &window.selections;
    let there = buffer.mode() == Mode::Composer
        && selections.len() == 1
        && !selections.mark_active().is_active()
        && selections.primary().cursor == buffer.text().len();
    let (host, _) = window.docked().filter(|_| there)?;
    editor.dock_carrier(host)
}

/// The row of a window of `rows` rows that `M-r` goes to: the middle with no argument, then
/// the top and the bottom on repeats; with N, row N, from the bottom if negative, within the
/// window.
fn window_line(args: Args, repeats: usize, rows: usize) -> usize {
    let last = rows.saturating_sub(1);
    let n = match args.raw() {
        None => match repeats % 3 {
            0 => return rows / 2,
            1 => 0,
            _ => -1,
        },
        Some(prefix) => prefix.value(),
    };
    if n >= 0 {
        n.unsigned_abs().min(last)
    } else {
        rows.saturating_sub(n.unsigned_abs())
    }
}

fn move_to_window_line_top_bottom(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    // The rows the person sees, above a composer's float (ADR 0308, as amended).
    let rows = ctx.editor.rows_seen();
    let line = window_line(args, ctx.repeats(), rows);
    // The rows the window shows, wrapped ones too: a seek to the top and one conversion a row.
    let mut screen = Screen::default();
    ctx.editor.screen_of(ctx.editor.window().id(), &mut screen);
    if screen.rows().is_empty() {
        return Ok(());
    }
    // A row of a block below a line goes to that line's last row (ADR 0250).
    let start = screen.rows().get(..=line).and_then(|rows| {
        let row = rows.iter().rev().find(|row| row.block.is_none())?;
        Some(row.start)
    });
    move_cursors(ctx, |display, s| {
        s.move_to(start.unwrap_or_else(|| motion::buffer_end(display)));
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::commands::tests::{cursor, editor, run};
    use oso_core::buffer::{BufferId, PictureGrid, PictureTile};
    use oso_core::command::{Args, Effects};
    use oso_core::display_map::Block;
    use oso_core::editor::Editor;
    use oso_core::selection::SelectionSet;

    #[test]
    fn char_motion_moves_by_cluster_and_redraws() {
        let mut editor = editor("aか\u{3099}🇯🇵b");
        assert!(run(&mut editor, "forward-char", Args::NONE).1.redraw);
        assert_eq!(cursor(&editor), 1);
        let _ = run(&mut editor, "forward-char", Args::numeric(2));
        assert_eq!(cursor(&editor), 1 + 6 + 8);
        let _ = run(&mut editor, "backward-char", Args::numeric(-1));
        assert_eq!(cursor(&editor), 16);
        let _ = run(&mut editor, "backward-char", Args::numeric(3));
        assert_eq!(cursor(&editor), 1);
    }

    #[test]
    fn char_motion_at_the_ends_signals_and_does_not_redraw() {
        let mut editor = editor("ab");
        assert_eq!(
            run(&mut editor, "backward-char", Args::NONE),
            (Err("Beginning of buffer".into()), Effects::default())
        );
        assert_eq!(
            run(&mut editor, "forward-char", Args::numeric(0)),
            (Ok(()), Effects::default())
        );
        let (result, effects) = run(&mut editor, "forward-char", Args::numeric(isize::MAX));
        assert_eq!(result, Err("End of buffer".into()));
        assert!(effects.redraw, "it moved as far as it could");
        assert_eq!(cursor(&editor), 2);
        assert_eq!(
            run(&mut editor, "backward-char", Args::numeric(isize::MIN)),
            (Err("End of buffer".into()), Effects::default())
        );
    }

    #[test]
    fn a_count_that_reads_too_much_stops_and_signals_and_past_the_edge_needs_no_walk() {
        // Line breaks cost the most to read.
        let len = 1 << 15;
        let mut editor = editor(&"\n".repeat(len));
        let (result, effects) = run(&mut editor, "forward-char", Args::numeric(1 << 15));
        assert_eq!(result, Err("Count too large".into()));
        assert!(effects.redraw);
        let stopped = cursor(&editor);
        assert!(stopped > 0 && stopped < len, "{stopped}");
        let (result, _) = run(&mut editor, "forward-char", Args::numeric(isize::MAX));
        assert_eq!(result, Err("End of buffer".into()));
        assert_eq!(cursor(&editor), len, "it went to the end");
        let (result, _) = run(&mut editor, "backward-char", Args::numeric(1 << 15));
        assert_eq!(result, Err("Count too large".into()));
        assert!(cursor(&editor) > 0);
    }

    #[test]
    fn a_large_count_on_a_long_line_goes_all_the_way() {
        let mut editor = editor(&"x".repeat(100_000));
        let (result, _) = run(&mut editor, "forward-char", Args::numeric(99_000));
        assert_eq!((result, cursor(&editor)), (Ok(()), 99_000));
        let (result, _) = run(&mut editor, "backward-char", Args::numeric(90_000));
        assert_eq!((result, cursor(&editor)), (Ok(()), 9_000));
    }

    /// Three pictures in a row below the label `l!`, and one under the first.
    fn pictures() -> (Editor, BufferId) {
        let mut editor = editor("");
        let id = editor.add_native_session_buffer("*claude: x*");
        editor.replace_native_rows(id, 0..0, "a\nl!\nb\n", &[]);
        editor.show(id);
        let block = Block {
            line: 1,
            height: 110,
            key: 7,
        };
        assert!(editor.set_blocks(id, 0..4, &[block]));
        let tiles = [(0, 0), (50, 0), (100, 0), (0, 60)].map(|(left, top)| PictureTile {
            picture: None,
            left,
            top,
            width: 40,
            height: 40,
        });
        let grid = PictureGrid {
            column: 0,
            tiles: tiles.to_vec(),
            at: 0,
        };
        editor.set_picture_grids(id, HashMap::from([(7, grid)]));
        editor.current_mut().0.selections = SelectionSet::new(2);
        (editor, id)
    }

    #[test]
    fn char_and_line_motions_go_among_a_grids_pictures_and_then_on() {
        let (mut editor, id) = pictures();
        let mut go = |name, args, at, offset| {
            let (result, effects) = run(&mut editor, name, args);
            assert_eq!(result, Ok(()), "{name}");
            assert!(effects.redraw, "{name}");
            let grid = editor.buffer(id).unwrap().picture_grid(7).unwrap();
            assert_eq!((grid.at, cursor(&editor)), (at, offset), "{name}");
        };
        go("forward-char", Args::NONE, 1, 2);
        go("next-line", Args::NONE, 3, 2);
        go("previous-line", Args::NONE, 0, 2);
        go("forward-char", Args::numeric(2), 2, 2);
        go("backward-char", Args::NONE, 1, 2);
        // What is left past the first goes on from the line's start, past the last its end.
        go("backward-char", Args::numeric(2), 0, 1);
        go("next-line", Args::NONE, 0, 4);
        go("forward-char", Args::numeric(4), 3, 5);
        go("previous-line", Args::NONE, 3, 2);
        go("next-line", Args::NONE, 3, 5);
        // Other motions move in the line as ever.
        go("previous-line", Args::NONE, 3, 2);
        go("move-end-of-line", Args::NONE, 3, 4);
    }

    #[test]
    fn word_motion_counts_and_stays_silent_at_the_edges() {
        let mut editor = editor("one two three");
        assert!(run(&mut editor, "forward-word", Args::NONE).1.redraw);
        assert_eq!(cursor(&editor), 3);
        let _ = run(&mut editor, "forward-word", Args::numeric(2));
        assert_eq!(cursor(&editor), 13);
        assert_eq!(
            run(&mut editor, "forward-word", Args::NONE),
            (Ok(()), Effects::default()),
            "no signal and no frame"
        );
        let _ = run(&mut editor, "forward-word", Args::numeric(-1));
        assert_eq!(cursor(&editor), 8);
        let _ = run(&mut editor, "backward-word", Args::numeric(-1));
        assert_eq!(cursor(&editor), 13);
        assert_eq!(
            run(&mut editor, "backward-word", Args::numeric(0)),
            (Ok(()), Effects::default())
        );
        assert_eq!(
            run(&mut editor, "backward-word", Args::numeric(isize::MAX)).0,
            Ok(())
        );
        assert_eq!(cursor(&editor), 0);
        let (result, _) = run(&mut editor, "forward-word", Args::numeric(isize::MIN));
        assert_eq!((result, cursor(&editor)), (Ok(()), 0));
    }

    #[test]
    fn word_motion_past_what_a_command_reads_stops_where_it_got_to_and_signals() {
        let mut editor = editor(&"a\n".repeat(1 << 15));
        let (result, effects) = run(&mut editor, "forward-word", Args::numeric(isize::MAX));
        assert_eq!(result, Err("Count too large".into()));
        assert!(effects.redraw, "it moved");
        assert!(cursor(&editor) > 0 && cursor(&editor) < 2 << 15);
    }

    #[test]
    fn line_start_toggles_with_the_first_non_blank_character() {
        let mut editor = editor("  \t\u{3000}code here  \nnext");
        let code = "  \t\u{3000}".len();
        // From the start of the line, then from each of its two places, then from
        // elsewhere.
        let name = "mwim-beginning-of-code-or-line";
        assert!(run(&mut editor, name, Args::NONE).1.redraw);
        assert_eq!(cursor(&editor), code);
        let _ = run(&mut editor, name, Args::NONE);
        assert_eq!(cursor(&editor), 0);
        let _ = run(&mut editor, "forward-char", Args::numeric(6));
        let _ = run(&mut editor, name, Args::NONE);
        assert_eq!(cursor(&editor), code);
    }

    #[test]
    fn line_end_toggles_with_the_end_before_trailing_blanks() {
        let text = "code here \t\u{3000}\nnext";
        let mut editor = editor(text);
        let code = "code here".len();
        let end = "code here \t\u{3000}".len();
        let name = "mwim-end-of-code-or-line";
        assert!(run(&mut editor, name, Args::NONE).1.redraw);
        assert_eq!(cursor(&editor), code);
        let _ = run(&mut editor, name, Args::NONE);
        assert_eq!(cursor(&editor), end);
        let _ = run(&mut editor, name, Args::NONE);
        assert_eq!(cursor(&editor), code);
    }

    #[test]
    fn toggling_a_line_with_nothing_to_toggle() {
        let (start, end) = ("mwim-beginning-of-code-or-line", "mwim-end-of-code-or-line");
        // No blanks: one place at each end.
        let mut plain = editor("abc");
        let _ = run(&mut plain, end, Args::NONE);
        assert_eq!(cursor(&plain), 3);
        assert_eq!(
            run(&mut plain, end, Args::NONE),
            (Ok(()), Effects::default())
        );
        let _ = run(&mut plain, start, Args::NONE);
        assert_eq!(cursor(&plain), 0);
        assert_eq!(
            run(&mut plain, start, Args::NONE),
            (Ok(()), Effects::default())
        );
        // Nothing but blanks: the two ends.
        let mut blanks = editor("   ");
        let _ = run(&mut blanks, start, Args::NONE);
        assert_eq!(cursor(&blanks), 3);
        let _ = run(&mut blanks, end, Args::NONE);
        assert_eq!(cursor(&blanks), 0);
        let _ = run(&mut blanks, end, Args::NONE);
        assert_eq!(cursor(&blanks), 3);
        // An empty line.
        let mut empty = editor("");
        assert_eq!(
            run(&mut empty, start, Args::NONE),
            (Ok(()), Effects::default())
        );
        assert_eq!(
            run(&mut empty, end, Args::NONE),
            (Ok(()), Effects::default())
        );
    }

    #[test]
    fn toggling_takes_a_count_of_lines() {
        let (start, end) = ("mwim-beginning-of-code-or-line", "mwim-end-of-code-or-line");
        let mut editor = editor("  a  \n  b  \n  c  ");
        let _ = run(&mut editor, start, Args::numeric(2));
        assert_eq!(cursor(&editor), 6 + 2, "the next line's first non-blank");
        let _ = run(&mut editor, start, Args::numeric(2));
        assert_eq!(cursor(&editor), 12 + 2, "a count does not toggle");
        let _ = run(&mut editor, end, Args::numeric(0));
        assert_eq!(cursor(&editor), 6 + 3, "the line before");
        let _ = run(&mut editor, end, Args::numeric(isize::MAX));
        assert_eq!(cursor(&editor), 12 + 3);
        let _ = run(&mut editor, start, Args::numeric(isize::MIN));
        assert_eq!(cursor(&editor), 2);
    }

    #[test]
    fn line_motion_keeps_the_goal_and_signals_at_the_ends() {
        let mut editor = editor("abcd\nx\nabcd");
        let _ = run(&mut editor, "forward-char", Args::numeric(3));
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 6, "end of the short line");
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 10, "back at column 3");
        let (result, _) = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(result, Err("End of buffer".into()));
        assert_eq!(cursor(&editor), 11);
        let _ = run(&mut editor, "previous-line", Args::numeric(2));
        assert_eq!(cursor(&editor), 3, "the goal column is kept");
        let (result, _) = run(&mut editor, "previous-line", Args::NONE);
        assert_eq!(result, Err("Beginning of buffer".into()));
        assert_eq!(cursor(&editor), 0);
    }

    #[test]
    fn line_motion_stays_at_line_ends_once_there_but_not_from_an_empty_line() {
        let mut editor = editor("abc\n\nabcdef\nabcd");
        let _ = run(&mut editor, "move-end-of-line", Args::NONE);
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 4, "the empty line");
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 11, "the end of the long line");
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 16, "the end of the last");

        // Start at an empty line by motion: column 0 stays the goal.
        let mut editor = crate::commands::tests::editor("abc\n\nabcdef\n");
        let _ = run(&mut editor, "next-line", Args::NONE);
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 5, "from the start of the line above");
        let _ = run(&mut editor, "previous-line", Args::NONE);
        let _ = run(&mut editor, "beginning-of-buffer", Args::NONE);
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 4);
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 5, "goal 0, not the line's end");

        // Going to the end of an empty line on purpose counts, as in Emacs.
        let mut editor = crate::commands::tests::editor("\nabcdef\n");
        let _ = run(&mut editor, "move-end-of-line", Args::NONE);
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 7);
        let mut editor = crate::commands::tests::editor("\nabcdef\n");
        let _ = run(&mut editor, "mwim-end-of-code-or-line", Args::NONE);
        let _ = run(&mut editor, "next-line", Args::NONE);
        assert_eq!(cursor(&editor), 7);
    }

    #[test]
    fn line_and_buffer_ends() {
        let mut editor = editor("ab\r\ncd\nef\ngh\nij\nkl\nmn\nop\nqr\nst\n");
        let _ = run(&mut editor, "move-end-of-line", Args::NONE);
        assert_eq!(cursor(&editor), 2);
        let _ = run(&mut editor, "move-beginning-of-line", Args::numeric(2));
        assert_eq!(cursor(&editor), 4);
        let _ = run(&mut editor, "end-of-buffer", Args::NONE);
        assert_eq!(cursor(&editor), 31);
        let _ = run(&mut editor, "beginning-of-buffer", Args::NONE);
        assert_eq!(cursor(&editor), 0);
        let _ = run(&mut editor, "beginning-of-buffer", Args::numeric(5));
        assert_eq!(cursor(&editor), 16, "the line after the middle");
        let _ = run(&mut editor, "end-of-buffer", Args::numeric(10));
        assert_eq!(cursor(&editor), 4, "the line after the start");
    }
}
