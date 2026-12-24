//! `*Spaces*` in the side window (ADR 0121, Q1): shown on its own while oso has a session
//! that is not archived and spaces are on (ADR 0194), until the person hides it; rendered to the side window's width only
//! while it is shown, with point and the mark kept on the rows they were on, and not while a
//! region shows in it, selected, which the list would tear: it is once the region ends.
//!
//! Must not depend on: how a frame is drawn, or key presses.
//!
//! `*Spaces*` is an internal buffer, read-only, and withheld from agents: its recaps are
//! sessions' screen text (Q7). While it is shown, the agent channel's commands answer in the
//! echo area only. Its marks and quiet text are drawn in the state faces, as highlights the
//! list gives with its text, and a working mark spins while one is in view (ADR 0131), and a
//! waiting row blinks, its faces alone set again on each beat (ADR 0140, as amended). Which
//! of its lines a fill is behind is kept for the frame, and which a worktree shares with its
//! session for the keys; and its modeline says how to enter it or leave it,
//! as it is selected or not (ADR 0140).

use std::path::PathBuf;
use std::time::Instant;

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::selection::{Selection, SelectionSet};
use oso_core::window::{Screen, WindowId};

pub(super) use self::room::Rooms;
use crate::app::App;
use crate::sessions::list::{Entry, Key, Line, Rendered, SpaceBands, point_line, same_line};
use crate::sessions::recap::{clean, without_spinner};
use crate::sessions::spaces::SpaceId;
use crate::sessions::spinner::Clock;
use crate::sessions::width;

/// The list's buffer name.
pub(in crate::app) const BUFFER: &str = "*Spaces*";

/// What the app keeps of `*Spaces*`.
#[derive(Debug, Default)]
pub(super) struct View {
    /// The internal buffer, once made. Kept by its id, never found by its name.
    pub(super) buffer: Option<BufferId>,
    /// What each line of it shows, as last rendered.
    pub(super) lines: Vec<Line>,
    /// oso showed it in the side window, and has not seen it go since.
    pub(super) shown: bool,
    /// The person hid it: it is not shown again on its own while this oso runs.
    pub(super) hidden: bool,
    /// What it was as spaces went off, for when they come on (ADR 0194).
    pub(super) left: super::requests::on_off::PaneLeft,
    /// The text it was last given, so that the same text is not set again.
    text: String,
    /// The highlights it was last given, so that a blink's beat sets its faces alone.
    highlights: Vec<(std::ops::Range<usize>, oso_core::syntax::Highlight)>,
    /// The pane's clock: the spinner of working marks and the blink of waiting rows.
    pub(super) clock: Clock,
    /// oso's window is hidden: nothing spins.
    occluded: bool,
    /// The tree's projects and their listings (ADR 0131).
    pub(super) pane: super::pane::Pane,
    /// The pane's width as `<` and `>` left it, for this oso (ADR 0131, Q7).
    columns: Option<usize>,
    /// `[sessions] pane_width` in force.
    configured: Option<usize>,
    /// The room between its groups, as last set.
    rooms: Rooms,
    /// Its lines on a band, as last rendered, for the frame.
    bands: SpaceBands,
    /// Its rows that are a worktree's and its only session's at once, as last rendered, in
    /// order: the line, the space and the worktree.
    merged: Vec<(usize, SpaceId, PathBuf)>,
    /// The keys that select it its modeline names, as bound when last asked (ADR 0143), until
    /// the user's keys or menus change.
    enter_keys: Option<String>,
    /// A region shows in its window, so it was not rendered again: it is once the region ends.
    pub(super) held: bool,
    /// The person's own input came since the list last looked at its region.
    person_acted: bool,
    /// The region that shows in its window came with the person's own input.
    persons_region: bool,
}

impl View {
    /// A list of `lines`, of which `merged` are worktrees' too.
    #[cfg(test)]
    pub(super) fn of_rows(lines: Vec<Line>, merged: Vec<(usize, SpaceId, PathBuf)>) -> Self {
        Self {
            lines,
            merged,
            ..Self::default()
        }
    }

    /// The worktree whose row line `line` is, when it is its only session's at once (ADR 0140,
    /// "A calm pane, as amended"): its space and directory.
    pub(super) fn merged_at(&self, line: usize) -> Option<(&SpaceId, &PathBuf)> {
        let (first, id, path) = last_to(&self.merged, line)?;
        (self.lines.get(*first) == self.lines.get(line)).then_some((id, path))
    }

    /// The worktree the session's row at `line` is in: the one whose row it is or is nested
    /// under, else the one whose heading is above its run of sessions. A session listed by
    /// state, under a group's heading, is in none.
    pub(super) fn worktree_at(&self, line: usize) -> Option<(&SpaceId, &PathBuf)> {
        let run = self.lines.get(..line)?;
        let above = run.iter().rposition(|row| !matches!(row, Line::Session(_)));
        let merged = last_to(&self.merged, line).filter(|(at, ..)| Some(*at) > above);
        if let Some((_, id, path)) = merged {
            return Some((id, path));
        }
        match &run[above?] {
            Line::Worktree(id, path) => Some((id, path)),
            _ => None,
        }
    }
}

/// The last of `merged` at or before `line`.
fn last_to(
    merged: &[(usize, SpaceId, PathBuf)],
    line: usize,
) -> Option<&(usize, SpaceId, PathBuf)> {
    merged[..merged.partition_point(|(at, ..)| *at <= line)].last()
}

impl super::Watch {
    /// The lines of the list drawn on a band, as last rendered (ADR 0140): a method of the
    /// watch alone, so that a frame borrows it beside the app's view.
    pub(in crate::app) fn pane_bands(&self) -> &SpaceBands {
        &self.view.bands
    }

    /// `[sessions.notify]` in force.
    pub(in crate::app) fn set_toggles(&mut self, toggles: crate::sessions::attention::Toggles) {
        self.attention.set_toggles(toggles);
    }

    /// `[sessions] spinner` in force (ADR 0131, Q14).
    pub(in crate::app) fn set_spinner(&mut self, on: bool) {
        self.view.clock.set_spinner(on);
        self.stale = true;
    }

    /// `[sessions] blink` in force (ADR 0140, as amended).
    pub(in crate::app) fn set_blink(&mut self, on: bool) {
        self.view.clock.set_blink(on);
        self.stale = true;
    }
}

impl super::Watch {
    /// The clock of `*Spaces*`' marks.
    pub(in crate::app) fn clock(&self) -> &Clock {
        &self.view.clock
    }

    /// Whether oso's window is hidden: nothing turns or blinks in it.
    pub(in crate::app) fn out_of_sight(&self) -> bool {
        self.view.occluded
    }
}

impl App {
    /// The pane's width in force (ADR 0131, Q7): as `<` and `>` left it, else
    /// `[sessions] pane_width`, else 44 columns.
    fn pane_columns(&self) -> usize {
        let view = &self.watch.view;
        view.columns.or(view.configured).unwrap_or(width::DEFAULT)
    }

    /// `[sessions] pane_width` in force: a new one replaces the width `<` and `>` left.
    pub(in crate::app) fn set_pane_width(&mut self, configured: Option<usize>) {
        if configured != self.watch.view.configured {
            self.watch.view.configured = configured;
            self.watch.view.columns = None;
            self.refit_sessions_side();
        }
    }

    /// `<` and `>`: the pane `columns` wider, narrower if negative, within 24 to 80, for this
    /// oso; never written to the configuration (the author, 2026-11-15).
    pub(super) fn change_pane_width(&mut self, columns: isize) {
        let from = self.pane_columns();
        let to = width::changed(from, columns);
        if to == from {
            let edge = if columns > 0 { "widest" } else { "narrowest" };
            return self
                .editor
                .message(format!("*Spaces* is at its {edge}, {to} columns"));
        }
        self.watch.view.columns = Some(to);
        self.refit_sessions_side();
        self.editor.done(format!("*Spaces*: {to} columns"));
    }

    /// The side window at the width in force while it shows `*Spaces*`, rendered again.
    fn refit_sessions_side(&mut self) {
        if self.sessions_list_shown()
            && let Some(buffer) = self.watch.view.buffer
        {
            self.editor.show_side_window(buffer, self.pane_columns());
        }
        self.watch.stale = true;
    }

    /// The `*Spaces*` buffer: the one kept, or a new one, withheld from agents.
    pub(super) fn sessions_buffer(&mut self) -> BufferId {
        let kept = self
            .watch
            .view
            .buffer
            .filter(|id| self.editor.buffer(*id).is_some_and(Buffer::is_internal));
        let id = kept.unwrap_or_else(|| self.editor.add_internal_buffer(BUFFER, Mode::Sessions));
        if let Some(buffer) = self.editor.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        self.watch.view.buffer = Some(id);
        id
    }

    /// Whether the side window shows `*Spaces*`.
    pub(super) fn sessions_list_shown(&self) -> bool {
        let Some(side) = self.editor.side_window() else {
            return false;
        };
        self.watch.view.buffer.is_some()
            && self.editor.window_by_id(side).map(|w| w.buffer()) == self.watch.view.buffer
    }

    /// Shows `*Spaces*` in the side window, not selected, rendered.
    pub(super) fn show_sessions_side(&mut self) {
        let buffer = self.sessions_buffer();
        self.editor.show_side_window(buffer, self.pane_columns());
        self.watch.view.shown = true;
        self.watch.view.hidden = false;
        self.watch.stale = true;
    }

    /// Shows the side window on its own while a session is not archived and spaces are on,
    /// unless the person hid it (Q1), and renders `*Spaces*` while it is shown. Returns whether
    /// what shows changed.
    pub(super) fn show_sessions_list(&mut self, entries: &[Entry], now: Instant) -> bool {
        let mut changed = false;
        if self.watch.view.shown && !self.sessions_list_shown() {
            // `C-x 0` in it, or another command, took it away.
            self.watch.view.shown = false;
            self.watch.view.hidden = true;
        }
        let any = entries
            .iter()
            .any(|entry| matches!(entry.key, Key::Hosted(_)) && !entry.archived);
        let on = !self.watch.spaces.is_off();
        if any && on && !self.watch.view.hidden && self.editor.side_window().is_none() {
            let buffer = self.sessions_buffer();
            self.editor.show_side_window(buffer, self.pane_columns());
            self.watch.view.shown = true;
            self.watch.view.text.clear();
            changed = true;
        }
        if self.sessions_list_shown() {
            changed |= self.render_sessions(entries, now);
        } else {
            self.watch.view.clock.stop();
        }
        changed
    }

    /// Whether `*Spaces*` could blink now: shown, not hidden by the system, with `[sessions]
    /// blink` on.
    pub(super) fn sessions_may_blink(&self) -> bool {
        !self.watch.view.occluded && self.watch.view.clock.blinks() && self.sessions_list_shown()
    }

    /// When the spinner's next frame or the blink's next beat is due, while it runs and no
    /// jump holds it.
    pub(super) fn sessions_clock_due(&self) -> Option<Instant> {
        if self.sessions_clock_held() {
            return None;
        }
        self.watch.view.clock.due()
    }

    /// Whether a jump or the person's region holds the list's clock, and the words with it.
    pub(super) fn sessions_clock_held(&self) -> bool {
        jump_holds_sessions(&self.editor) || self.sessions_region_shown()
    }

    /// The spinner's next frame or the blink's next beat, if due at `now`: the list is drawn
    /// again with it, as its ages are, so that no candidate is made again. While a jump is
    /// under way, they wait for it to end (ADR 0116).
    pub(super) fn tick_sessions(&mut self, now: Instant) {
        if self.sessions_clock_held() {
            return;
        }
        if self.watch.view.clock.due().is_some_and(|due| now >= due) {
            self.watch.stale = true;
            self.watch.aging = true;
        }
    }

    /// Whether a region the person's input set shows in `*Spaces*`' window, selected: the list
    /// is not rendered again, and its spinner, its blink and its ages wait, until it ends, so
    /// that nothing tears it.
    pub(super) fn sessions_region_shown(&self) -> bool {
        self.watch.view.persons_region && self.any_sessions_region()
    }

    /// Whether any region shows in `*Spaces*`' window, selected.
    fn any_sessions_region(&self) -> bool {
        let (Some(side), Some(buffer)) = (self.editor.side_window(), self.watch.view.buffer) else {
            return false;
        };
        region_shown(&self.editor, side, buffer)
    }

    /// The person's own input came: a region in `*Spaces*` after it is theirs.
    pub(in crate::app) fn spaces_person_acted(&mut self) {
        self.watch.view.person_acted = true;
    }

    /// Before the list is made again: the region in `*Spaces*` is the person's once their input
    /// came while it shows, until it ends.
    pub(super) fn note_spaces_region(&mut self) {
        let acted = std::mem::take(&mut self.watch.view.person_acted);
        if !self.any_sessions_region() {
            self.watch.view.persons_region = false;
        } else if acted {
            self.watch.view.persons_region = true;
        }
    }

    /// oso's window was hidden, or shown again: the spinner stops while it is hidden, and
    /// starts again with the next drawing of the list.
    pub(in crate::app) fn sessions_occluded(&mut self, occluded: bool) {
        self.watch.view.occluded = occluded;
        if occluded {
            self.watch.view.clock.stop();
        } else {
            self.watch.stale = true;
        }
    }

    /// Renders `*Spaces*` to the side window's width, point kept on what its row showed.
    /// Returns whether what it shows changed: its text, its faces or its lit cells.
    fn render_sessions(&mut self, entries: &[Entry], now: Instant) -> bool {
        let (Some(side), Some(buffer)) = (self.editor.side_window(), self.watch.view.buffer) else {
            return false;
        };
        let tree = self.sessions_tree();
        let held = self.pane_holds_folds();
        self.watch.list.hold(held);
        self.watch.list.set_tree(tree);
        self.note_pane_focus();
        if self.sessions_region_shown() {
            // As a region in an Emacs buffer stays put while the frame changes around it: the
            // text and the lines its rows act on wait for it to end, `C-g` or `M-w`.
            self.watch.view.held = true;
            return false;
        }
        self.watch.view.held = false;
        let Some(window) = self.editor.window_by_id(side) else {
            return false;
        };
        let width = window.size().columns;
        let scroll = window.scroll();
        let shown = !self.watch.view.occluded;
        (self.watch.view.clock).in_step(self.hosting.natives.doing_clock());
        let frame = shown.then(|| self.watch.view.clock.frame(now)).flatten();
        self.watch.list.set_spin(frame);
        let lit = shown.then(|| self.watch.view.clock.lit(now)).flatten();
        let watched = self.watched_session().map(Key::Hosted);
        self.watch.list.set_blink(lit, watched);
        let shown = self.shown_session().map(Key::Hosted);
        self.watch.list.set_shown(shown, entries);
        let mut rendered = self.watch.list.render(entries, width, now);
        let same = rendered.text == self.watch.view.text
            && self
                .editor
                .buffer(buffer)
                .is_some_and(|kept| kept.text().len() == rendered.text.len());
        let lit_moved = rendered.bands.lit != self.watch.view.bands.lit;
        self.watch.view.bands = std::mem::take(&mut rendered.bands);
        self.watch.view.merged = std::mem::take(&mut rendered.merged);
        let same_faces = same && rendered.highlights == self.watch.view.highlights;
        let rooms = (self.watch.view.rooms).at(std::mem::take(&mut rendered.rooms));
        let rooms_moved = rooms != self.watch.view.rooms;
        if same && rooms_moved {
            rooms.set(&mut self.editor, buffer);
        }
        if !same_faces {
            // A blink's beat changes faces alone: its text is not set again, so nothing is
            // shaped again (ADR 0140, as amended).
            if !same {
                let was = &self.watch.view.lines;
                let shown = (&rendered, &rooms);
                put_rows(&mut self.editor, (side, buffer), was, shown, scroll);
            }
            self.editor
                .set_internal_highlights(buffer, rendered.faces());
            self.watch.view.highlights = std::mem::take(&mut rendered.highlights);
        }
        self.watch.view.rooms = rooms;
        // Once the text is in, as the frame draws it.
        let spinning = frame.is_some() && shows_any(&self.editor, side, &rendered.spinning);
        let blinking = lit.is_some() && shows_any(&self.editor, side, &rendered.blinking);
        self.watch.view.clock.drawn(spinning, blinking, now);
        if same {
            self.watch.view.lines = rendered.lines;
            return !same_faces || lit_moved || rooms_moved;
        }
        self.watch.view.lines = rendered.lines;
        self.watch.view.text = rendered.text;
        true
    }

    /// Session `session`'s terminal's title as its row may show it (ADR 0140, Q2): cleaned as a
    /// recap is, without its spinner, and with no braille blank, which draws as nothing and so
    /// could pad a label. Empty while it has no terminal.
    pub(super) fn row_title(&self, session: &crate::sessions::hosted::Hosted) -> String {
        (session.buffer)
            .and_then(|id| self.terminals.map.get(id))
            .map(|terminal| {
                let title = without_spinner(&terminal.title).replace('\u{2800}', " ");
                clean(&title)
            })
            .unwrap_or_default()
    }

    /// Whether `*Spaces*` has the person's keys, so that nothing in it opens or folds by itself
    /// (ADR 0140, "A calm pane, as amended"): selected, in a focused oso window.
    pub(super) fn pane_holds_folds(&self) -> bool {
        let side = self.editor.side_window();
        self.terminals.focused
            && side == Some(self.editor.tiled().0.id())
            && self.sessions_list_shown()
    }

    /// Says on the pane's modeline how to enter it, or, while it is selected, how to leave it
    /// (ADR 0140): before each frame, as the selection may have changed with any key.
    pub(in crate::app) fn note_pane_focus(&mut self) {
        let (Some(side), Some(buffer)) = (self.editor.side_window(), self.watch.view.buffer) else {
            return;
        };
        let selected = self.editor.tiled().0.id() == side;
        // From any buffer, terminals among them: the global keys and the user's.
        let dispatcher = &self.dispatcher;
        let enter = (self.watch.view.enter_keys).get_or_insert_with(|| {
            let head = dispatcher.menu_head_anywhere("sessions");
            enter_keys(|name| dispatcher.where_is_anywhere(name), head)
        });
        let note = self.watch.list.modeline_note(selected, enter);
        if (self.editor.buffer(buffer)).is_some_and(|b| b.mode_note() != note) {
            self.editor.set_mode_note(buffer, note);
        }
    }

    /// Forgets the keys the pane's modeline names, as the user's keys or menus changed.
    pub(in crate::app) fn forget_pane_keys(&mut self) {
        self.watch.view.enter_keys = None;
    }

    /// What line `line` of `*Spaces*` shows, as last rendered.
    pub(super) fn sessions_line(&self, line: usize) -> Option<&Line> {
        self.watch.view.lines.get(line)
    }
}

/// The keys that select the pane from any buffer, terminals among them (ADR 0140, as amended
/// on 2026-12-21): those the person bound `sessions-select` to; else the keys of the menu head
/// `head` that runs `sessions`, with `C-u` inside the menu, as `C-u` before them goes to a
/// terminal's program; else `C-u` and the keys of `sessions`, as `where_is` names them.
pub(super) fn enter_keys(
    where_is: impl Fn(&str) -> String,
    head: Option<(String, String)>,
) -> String {
    let select = where_is("sessions-select");
    if !select.starts_with("M-x ") {
        return select;
    }
    if let Some((menu, head)) = head {
        return format!("{menu} C-u {head}");
    }
    let sessions = where_is("sessions");
    if sessions.starts_with("M-x ") {
        select
    } else {
        format!("C-u {sessions}")
    }
}

/// Whether a region shows in window `side`, selected, while it shows `buffer`. Not selected,
/// the list goes on changing under a region left there, which keeps to its rows: a state that
/// asks for the person must not wait on it.
pub(super) fn region_shown(editor: &Editor, side: WindowId, buffer: BufferId) -> bool {
    let window = editor.tiled().0;
    window.id() == side && window.buffer() == buffer && window.selections.mark_active().is_active()
}

/// Whether window `side` shows any of `lines` of its buffer, whole or cut at an edge, on the rows
/// the frame draws (ADR 0246).
fn shows_any(editor: &Editor, side: WindowId, lines: &[usize]) -> bool {
    if lines.is_empty() {
        return false;
    }
    let rows = editor
        .window_by_id(side)
        .map_or(0, |window| window.size().rows);
    let mut screen = Screen::default();
    editor.screen_of(side, &mut screen);
    let shown = screen.in_view(rows);
    let (Some(first), Some(last)) = (shown.first(), shown.last()) else {
        return false;
    };
    (lines.iter()).any(|line| (first.line..=last.line).contains(line))
}

/// Sets `rendered` as the text of `*Spaces*`, `buffer`, with `rooms` between its groups, in its
/// window `side`, whose lines showed `was`: point goes to the start of the line [`point_line`] says, and the mark to the
/// start of the line that shows what its line did, the region shown or not as it was, the view
/// kept at `scroll`. Point stays at the start where it has no such line. The mark whose row is gone
/// goes, so that a region never comes to hold a row it did not.
pub(super) fn put_rows(
    editor: &mut Editor,
    (side, buffer): (WindowId, BufferId),
    was: &[Line],
    (rendered, rooms): (&Rendered, &Rooms),
    scroll: oso_core::window::Scroll,
) {
    let (Some(window), Some(old)) = (editor.window_by_id(side), editor.buffer(buffer)) else {
        return;
    };
    let at = *window.selections.primary();
    let active = window.selections.mark_active();
    let row = |offset: usize| old.text().offset_to_point(offset.min(old.text().len())).row;
    let line_start = |line: usize| {
        let text = rendered.text.split_inclusive('\n').take(line);
        text.map(str::len).sum::<usize>()
    };
    let cursor = point_line(was, row(at.cursor), &rendered.lines).map(line_start);
    let mark = (at.mark.map(row))
        .and_then(|on| same_line(was, on, &rendered.lines))
        .map(line_start);
    editor.set_internal_text(buffer, &rendered.text);
    rooms.set(editor, buffer);
    if let Some(cursor) = cursor {
        let kept = Selection {
            cursor,
            mark,
            goal: None,
        };
        let mut selections = SelectionSet::from_parts(vec![kept], 0).unwrap_or_default();
        if mark.is_some() {
            selections.set_mark_active(active);
        }
        editor.restore_positions_in(side, selections, scroll);
    }
}

/// Whether a jump is under way, which `*Spaces*` may hold matches or labels of: its spinner,
/// its blink and its ages wait for it to end, as Emacs's avy draws what it waits on once
/// (ADR 0116). While the string is read, a frame would find the matches again and move them;
/// at the labels, one under a label would end the jump.
pub(super) fn jump_holds_sessions(editor: &Editor) -> bool {
    editor.jump().is_some()
}

mod room;
#[cfg(test)]
mod tests;
