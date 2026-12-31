//! The keys of `*Spaces*` (ADR 0121, Q6, step 3; ADR 0140): moving between its rows, and acting on the
//! row point is on. Each asks the host, which knows what each line shows.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host for the rest.
//!
//! Moving, by row or by heading, folding, regrouping, the pane's width and explaining are
//! `Look`. Showing a session puts its terminal
//! in front of the person's keys, pinning and archiving change which sessions ask for them,
//! resuming and stopping run or end a process, and renaming changes a name the person reads
//! the list by (ADR 0155): those are `Person`. So are opening a row's pull request, which
//! shows a page, and copying its address, which writes the clipboard (ADR 0243).

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{PullAct, RowAction, SessionRequest};
use oso_core::selection::SelectionSet;

/// The marks a row of `*Spaces*` begins with, after its indent: a fold, which every space,
/// repository, group, and worktree of several sessions has (ADR 0140), then each state's, then
/// the frames of a working mark that spins (ADR 0131). The list draws them, and never begins
/// another line with one.
pub const ROW_MARKS: &str = "▾▸⚠✗▶◆●○■⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏";

/// What begins the row of a worktree that no session marks (ADR 0140, "A calm pane, as
/// amended"): a character that draws as nothing, which the keys read as a mark, so that they
/// stop there.
pub const NO_MARK: char = '\u{2800}';

/// What `?` says in `*Spaces*` (ADR 0131, ADR 0140): the marks, then, after ` · `,
/// the keys. A working mark turns through [`crate::sessions::list::SPINNER`], `▶` only with
/// `[sessions] spinner = false`; a row waiting for the person blinks, unless `[sessions] blink
/// = false`. Each key is named as the pane's keymap binds it, which a test of its table holds
/// them to, and `?` itself goes unnamed.
pub const LEGEND: &str = "⚠ needs input (blinks)  ✗ failed  ⠋ working (▶ when still)  ◆ ready for review  ● done  ○ idle  ■ stopped  ⇄ claude.ai · RET show  n/p move  M-n/M-p headings  TAB fold  S-TAB fold all, open all, automatic  ←/→ close/open  q back  c new  w worktree  a add repo  / switch  s group  g refresh  </> width  P pin  r resume  k stop  A archive  F finish  D delete  M move worktree or session (space X?: its branch names X)  R rename  e explain  v view report  o open PR  y copy PR link";

/// How many columns `<` and `>` take from or give to the pane, once each (ADR 0131).
pub const PANE_STEP: isize = 4;

/// The folds' marks, which begin a space's, a repository's, a worktree's, a group's and a
/// quiet row's line (ADR 0140).
pub const FOLDS: [char; 2] = ['▾', '▸'];

/// The row `line`, a line of the list's text, begins, if it begins one: its indent in cells,
/// and its mark (ADR 0140). The one rule the keys and the mouse read rows by.
pub fn row_mark(line: impl IntoIterator<Item = char>) -> Option<(usize, char)> {
    let mut indent = 0;
    let first = line.into_iter().find(|c| {
        indent += usize::from(*c == ' ');
        *c != ' '
    });
    first
        .filter(|c| *c == NO_MARK || ROW_MARKS.contains(*c))
        .map(|c| (indent, c))
}

/// The commands of `*Spaces*`.
pub const COMMANDS: &[Command] = &[
    row(
        "sessions-show",
        "Show the session on this row in the window selected last, and select that window.\n\nA session of another space switches to that space first.",
        Reach::Person,
        show,
    ),
    Command {
        name: "sessions-next",
        doc: "Move to the next row of `*Spaces*`: a session, a space, a repository, a worktree or a group.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next,
        state: None,
    },
    Command {
        name: "sessions-previous",
        doc: "Move to the previous row of `*Spaces*`: a session, a space, a repository, a worktree or a group.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous,
        state: None,
    },
    Command {
        name: "sessions-next-heading",
        doc: "Move to the next space, repository, worktree or group row of `*Spaces*`.\n\nIn the list by state, the next group.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next_heading,
        state: None,
    },
    Command {
        name: "sessions-previous-heading",
        doc: "Move to the previous space, repository, worktree or group row of `*Spaces*`.\n\nIn the list by state, the previous group.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous_heading,
        state: None,
    },
    Command {
        name: "sessions-wider",
        doc: "Make the `*Spaces*` pane 4 columns wider, times the count, up to 80.\n\nFor this oso: `[sessions] pane_width` gives the width it starts at.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: wider,
        state: None,
    },
    Command {
        name: "sessions-narrower",
        doc: "Make the `*Spaces*` pane 4 columns narrower, times the count, down to 24.\n\nFor this oso: `[sessions] pane_width` gives the width it starts at.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: narrower,
        state: None,
    },
    row(
        "sessions-toggle-fold",
        "Fold or open the space, repository, worktree or group on this row, or the sessions nested under the session on it.\n\nWhat it folds or opens stays so, whatever the sessions in it do, until `sessions-cycle-folds`. On a space that shows its busy sessions, it opens the rest first.",
        Reach::Look,
        fold,
    ),
    row(
        "sessions-cycle-folds",
        "Fold every space of `*Spaces*`, then open everything in them, then leave it to the list, in turn.\n\nLeft to itself, the list opens the space in front, and of another its busy sessions. What `TAB` folded or opened goes back to that too.",
        Reach::Look,
        cycle_folds,
    ),
    row(
        "sessions-open",
        "Open the folded row at point; on an open one, move to the first row under it.",
        Reach::Look,
        open,
    ),
    row(
        "sessions-close",
        "Fold the open row at point; on a session or a folded row, move to the row it is under.",
        Reach::Look,
        close,
    ),
    Command {
        name: "sessions-refresh",
        doc: "Render `*Spaces*` again, its ages as of now.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: refresh,
        state: None,
    },
    Command {
        name: "sessions-regroup",
        doc: "Group `*Spaces*` by state, or by space.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: regroup,
        state: None,
    },
    row(
        "sessions-pin",
        "Pin the session on this row, or unpin it: pinned sessions come first in their group.",
        Reach::Person,
        pin,
    ),
    row(
        "sessions-archive",
        "Archive the session on this row, or bring an archived one back; on a space's row, close the space, as `space-close` does.\n\nAn archived session is listed last, folded, and is not brought back at the next start.",
        Reach::Person,
        archive,
    ),
    row(
        "sessions-finish",
        "On a space's row, show the plan of its finish in `*finish: SPACE*`, as `space-finish` does for the space in front (`F`).",
        Reach::Person,
        finish,
    ),
    row(
        "sessions-delete",
        "On a closed space's row, show the plan of its deletion in `*delete: spaces*`, as `space-delete` does (`D`).",
        Reach::Person,
        delete,
    ),
    row(
        "sessions-move",
        "On a linked worktree's row, move the worktree to another open space, or to `no space`, read with completion; the space its branch names comes first (`M`). On a session's own row, move the session: into a space, or out to `no space`.\n\nIts sessions, archived ones too, and its pull requests go with it. A space that lacks its repository is asked about once, then given it. Refused while a session in it runs: stop it first, and resume it after.",
        Reach::Person,
        move_worktree,
    ),
    row(
        "sessions-resume",
        "Resume the stopped session on this row, as `session-resume` does in its buffer.",
        Reach::Person,
        resume,
    ),
    row(
        "session-stop",
        "Hang up the terminal of the session on this row of `*Spaces*`, or of the session whose terminal is this buffer.\n\nIt asks first while the session works or needs input.",
        Reach::Person,
        stop,
    ),
    row(
        "session-rename",
        "Rename the session on this row of `*Spaces*`, or the session whose terminal is this buffer: its name in oso and its buffer's, `*claude: NAME*`.\n\nThe prompt holds its name now, and `M-p` empties it. The name is cleaned as `C-u claude` cleans one, refused if a secret was yanked into it, and no other session's or space's. A space's orchestrator is not renamed: its name is the space's, which the space's sessions message. A running claude keeps the name Claude Code's SendMessage knows it by until it is resumed; `/rename` in its terminal changes that at once.",
        Reach::Person,
        rename,
    ),
    Command {
        name: SESSION_RENAME_TO,
        doc: "Give the session `session-rename` asked about the name read in its prompt.",
        args: ArgSpec::Text {
            prompt: "Rename session to: ",
            history: "session-name",
        },
        reach: Reach::Person,
        run: rename_to,
        state: None,
    },
    Command {
        name: "sessions-help",
        doc: "Say what the marks of `*Spaces*` mean, and its keys, in the echo area.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: help,
        state: None,
    },
    row(
        "sessions-pull-open",
        "Open the pull request of the worktree on this row of `*Spaces*` in the browser area (`o`).

On a session's row, its worktree's; on an orchestrator's, the space's newest open one, else its newest; on a space's row, the space's issue, where it is on `github.com` or the host `GH_HOST` names (ADR 0275). With several, the open one, else the newest. The selection stays in the pane; in a build without oso's browser, the system's browser opens it. The address is oso's own, built from the repository and the number (ADR 0243).",
        Reach::Person,
        pull_open,
    ),
    row(
        "sessions-pull-copy-link",
        "Copy the address of the pull request of the worktree on this row of `*Spaces*` (`y`).

It is the pull request `o` opens (ADR 0243), or on a space's row its issue's.",
        Reach::Person,
        pull_copy_link,
    ),
    row(
        "sessions-explain",
        "Explain the last look at the screen of the session on this row, as `session-explain` does.",
        Reach::Look,
        explain,
    ),
];

/// The command whose prompt reads a session's new name, which the host opens for
/// `session-rename` with the session's name in it (ADR 0155).
pub const SESSION_RENAME_TO: &str = "session-rename-to";

/// A command of a row, with no argument.
const fn row(
    name: &'static str,
    doc: &'static str,
    reach: Reach,
    run: fn(&mut Ctx<'_>, Args) -> Result<(), CommandError>,
) -> Command {
    Command {
        name,
        doc,
        args: ArgSpec::None,
        reach,
        run,
        state: None,
    }
}

/// Asks the host to `action` the row point is on.
fn on_row(ctx: &mut Ctx<'_>, action: RowAction) -> Result<(), CommandError> {
    in_list(ctx)?;
    let line = ctx.editor.cursor_line();
    ctx.editor
        .request_session(SessionRequest::Row { line, action });
    Ok(())
}

fn in_list(ctx: &Ctx<'_>) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    if ctx.editor.current().1.mode() != Mode::Sessions {
        return Err(CommandError::new("Not in *Spaces*"));
    }
    Ok(())
}

fn show(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Show)
}

fn fold(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Fold)
}

fn pin(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Pin)
}

fn archive(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Archive)
}

fn finish(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Finish)
}

fn delete(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Delete)
}

fn move_worktree(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Move)
}

fn pull_open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Pull(PullAct::Open))
}

fn pull_copy_link(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Pull(PullAct::CopyLink))
}

fn resume(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Resume)
}

/// On a row of `*Spaces*`, or in a session's own terminal (`C-c a K`, ADR 0143).
fn stop(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if ctx.editor.current().1.mode() == Mode::Sessions {
        return on_row(ctx, RowAction::Stop);
    }
    let buffer = super::mode::session_buffer(ctx)
        .map_err(|_| CommandError::new("Not in *Spaces* or a session's buffer"))?;
    ctx.editor
        .request_session(SessionRequest::OnBuffer(buffer, RowAction::Stop));
    Ok(())
}

/// On a row of `*Spaces*`, or in a session's own terminal (`C-c a R`, ADR 0155): the host
/// opens the prompt of [`SESSION_RENAME_TO`] for it.
fn rename(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if ctx.editor.current().1.mode() == Mode::Sessions {
        return on_row(ctx, RowAction::Rename);
    }
    let buffer = super::mode::session_buffer(ctx)
        .map_err(|_| CommandError::new("Not in *Spaces* or a session's buffer"))?;
    ctx.editor
        .request_session(SessionRequest::OnBuffer(buffer, RowAction::Rename));
    Ok(())
}

fn rename_to(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    super::super::refuse_secret_answer(ctx, "A name holding what may be secret is not kept")?;
    let name = match ctx.answer().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => return Err(CommandError::new("No name")),
    };
    ctx.editor.request_session(SessionRequest::RenameTo(name));
    Ok(())
}

fn explain(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    on_row(ctx, RowAction::Explain)
}

fn cycle_folds(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx)?;
    ctx.editor.request_session(SessionRequest::CycleFolds);
    Ok(())
}

fn open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx)?;
    match row_at(ctx, ctx.editor.cursor_line()) {
        Some((_, '▸')) => on_row(ctx, RowAction::Fold),
        Some((_, '▾')) => step(ctx, 1, Stop::Row),
        _ => Ok(()),
    }
}

fn close(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx)?;
    let line = ctx.editor.cursor_line();
    match row_at(ctx, line) {
        Some((_, '▾')) => on_row(ctx, RowAction::Fold),
        Some((indent, _)) => {
            // The nearest row above that is further out: the one this one is under.
            let parent = (0..line)
                .rev()
                .find(|&above| row_at(ctx, above).is_some_and(|(outer, _)| outer < indent));
            if let Some(parent) = parent {
                go_to(ctx, parent);
            }
            Ok(())
        }
        None => Ok(()),
    }
}

/// Line `line` of the selected buffer's indent, in cells, and its first mark, if it begins a
/// row.
fn row_at(ctx: &Ctx<'_>, line: usize) -> Option<(usize, char)> {
    let text = ctx.editor.current().1.text();
    if line >= text.line_count() {
        return None;
    }
    let (start, end) = (text.line_start(line), text.line_end(line));
    row_mark(text.chunks_in_range(start..end).flat_map(str::chars))
}

/// Puts point at the start of line `line` of the selected buffer, in view.
fn go_to(ctx: &mut Ctx<'_>, line: usize) {
    let offset = ctx.editor.current().1.text().line_start(line);
    ctx.editor.current_mut().0.selections = SelectionSet::new(offset);
    ctx.editor.follow_cursor();
    ctx.request_redraw();
}

fn refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx)?;
    ctx.editor.request_session(SessionRequest::Refresh);
    Ok(())
}

fn help(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx)?;
    ctx.editor.message(LEGEND);
    Ok(())
}

fn regroup(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx)?;
    ctx.editor.request_session(SessionRequest::Regroup);
    Ok(())
}

fn next(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args.count(), Stop::Row)
}

fn previous(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args.count().saturating_neg(), Stop::Row)
}

fn wider(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    pane_width(ctx, args.count())
}

fn narrower(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    pane_width(ctx, args.count().saturating_neg())
}

/// Asks the host for the pane `steps` of [`PANE_STEP`] wider, narrower if negative.
fn pane_width(ctx: &mut Ctx<'_>, steps: isize) -> Result<(), CommandError> {
    in_list(ctx)?;
    let columns = steps.saturating_mul(PANE_STEP);
    ctx.editor
        .request_session(SessionRequest::PaneWidth(columns));
    Ok(())
}

fn next_heading(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args.count(), Stop::Heading)
}

fn previous_heading(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args.count().saturating_neg(), Stop::Heading)
}

/// Where a move of point stops.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// At any row: a session's first line, a worktree's, a project's or a group's.
    Row,
    /// At a space's, a repository's, a worktree's or a group's row (ADR 0131, ADR 0136).
    Heading,
}

/// Moves point `count` rows down, up if negative, to the start of a line `stop` stops at.
/// Stays at the last it reaches.
fn step(ctx: &mut Ctx<'_>, count: isize, stop: Stop) -> Result<(), CommandError> {
    in_list(ctx)?;
    let (window, buffer) = ctx.editor.current();
    let text = buffer.text();
    let from = text.offset_to_point(window.selections.primary().cursor).row;
    let last = text.line_count().saturating_sub(1);
    let stops = |row: usize| match (stop, row_at(ctx, row)) {
        (_, None) => false,
        (Stop::Row, Some(_)) => true,
        (Stop::Heading, Some((_, mark))) => is_heading(mark),
    };
    let mut row = from;
    for _ in 0..count.unsigned_abs() {
        let found = if count > 0 {
            (row + 1..=last).find(|&r| stops(r))
        } else {
            (0..row).rev().find(|&r| stops(r))
        };
        match found {
            Some(found) => row = found,
            None => break,
        }
    }
    if row != from {
        go_to(ctx, row);
    }
    Ok(())
}

/// Whether a row that begins with `mark` is a heading: a fold's mark, which a space, a
/// repository, a worktree and a group have and a session never does (ADR 0140).
fn is_heading(mark: char) -> bool {
    FOLDS.contains(&mark)
}

#[cfg(test)]
mod tests;
