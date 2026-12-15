//! The mouse in the app (ADR 0120, step 4b-2; ADR 0112). A press closes a server's description
//! at point (ADR 0138), and selects the window under it. A left press without Shift on a text
//! buffer's text also moves point to the cell under it, on the row whose pixels hold it
//! (ADR 0246), selected or not (ADR 0183), and a drag from it selects the region (ADR 0269);
//! the first press on a terminal not selected does only select it. A left press in the gap
//! after a card, or on a divider, drags that window's edge instead (`edge`, ADR 0298). A press
//! over the buffer
//! float is its own, acts in it as in a tiled window, and reaches nothing beneath; a press
//! elsewhere closes it (`float`, ADR 0269). `*Spaces*` in the side window takes a
//! left press itself (ADR 0131). In the selected window's terminal, a program that asked for
//! mouse reports gets them,
//! but never while it reads a password; otherwise, or with Shift held, a drag selects cells,
//! and the release enters copy mode with them as the region, as ghostel's (ADR 0203). The wheel
//! is `wheel`'s. While oso holds input (a prompt, a menu, a key sequence and the rest that
//! hold keys from a terminal), presses are dropped. A drag ends early, entering nothing, when the
//! window loses the focus, another press comes, or its window is no longer selected or oso
//! holds input.
//!
//! Must not depend on: how a frame is drawn, beyond the size of a cell and where a window's
//! text is.

use oso_core::buffer::BufferId;
use oso_core::frame::FloatFamily;
use oso_core::window::WindowId;
use oso_platform::window::{Held, Mouse, MouseAction, MouseButton, Position};
use oso_term::{Button, Pointer, PointerAction};

use super::super::App;
use super::super::cards::{float_grid, text_grid};
use super::reads_a_password;
use place::{text_place, whole};
use route::{PressGoes, route_press};

/// A cell of a terminal's screen, and the pointer in pixels from the screen's top left:
/// `(row, column, x, y)`.
pub(super) type At = (u16, u16, u32, u32);

/// What became of a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reported {
    /// Nothing went: no cell, no program, or a motion in the cell of the last.
    Skipped,
    Sent,
    /// The terminal's input queue was full, and the person was told.
    Full,
}

/// What the button pressed does until its release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    /// Nothing: the press selected a window, was dropped, or fell on no terminal's text.
    Nothing,
    /// oso selects cells of the terminal `buffer`, shown in `window`.
    Select { window: WindowId, buffer: BufferId },
    /// The press moved point in the text of `window`, a text buffer's; a drag selects the
    /// region from there (ADR 0269).
    Text { window: WindowId },
    /// The program in `buffer`, shown in `window`, gets the reports; `last` is where the
    /// last one went, for a release when the drag ends early.
    Report {
        window: WindowId,
        buffer: BufferId,
        last: Option<At>,
    },
    /// The press was in the gap after a window, or on its divider: the drag moves its edge
    /// (ADR 0298).
    Edge(edge::EdgeDrag),
}

/// The mouse as the app follows it.
#[derive(Default)]
pub(in crate::app) struct Pointing {
    /// The button held, and what its press began.
    pressed: Option<(MouseButton, Drag)>,
    /// The cell the last motion report went for, so that one goes per cell.
    reported: Option<(BufferId, u16, u16)>,
    /// Whether the window was asked to report moves with no button held.
    motion: bool,
    /// The areas the window was last given for the resize pointer (`edge`, ADR 0298).
    areas: Vec<oso_platform::window::PointerArea>,
}

impl Pointing {
    /// Ends the drag going on, if any, and returns it.
    fn take_drag(&mut self) -> Option<(MouseButton, Drag)> {
        self.reported = None;
        self.pressed.take()
    }

    /// Begins `drag` for `button`, once [`Pointing::take_drag`] ended any before it.
    fn begin(&mut self, button: MouseButton, drag: Drag) {
        self.pressed = Some((button, drag));
    }

    /// The drag `button`'s release ends, if one goes on for it.
    fn released(&self, button: MouseButton) -> Option<Drag> {
        let (pressed, drag) = self.pressed?;
        (pressed == button).then_some(drag)
    }
}

impl App {
    /// A mouse button pressed or released, or the pointer moved. Returns false for a move
    /// that did nothing, after which the event needs no more work.
    pub(in crate::app) fn handle_mouse(&mut self, mouse: Mouse) -> bool {
        // A press over the buffer float is its own and reaches nothing beneath it (ADR 0202,
        // ADR 0269).
        if let MouseAction::Press(button) = mouse.action
            && self.over_shown_float(mouse.at)
        {
            self.person_typed("mouse");
            self.key_after_composition();
            self.float_pressed(button, mouse.at, mouse.held);
            return true;
        }
        if !matches!(mouse.action, MouseAction::Moved) {
            self.person_typed("mouse");
            if let MouseAction::Press(button) = mouse.action {
                self.key_after_composition();
                // The completion popup and the description at point take a press over them;
                // one elsewhere puts the popup's preview in and closes it (ADR 0269). A
                // release closes neither.
                if self.popup_pressed(button, mouse.at) {
                    return true;
                }
            }
        }
        match mouse.action {
            MouseAction::Press(button) => self.mouse_pressed(button, mouse.at, mouse.held),
            MouseAction::Release(button) => self.mouse_released(button, mouse.at, mouse.held),
            MouseAction::Moved => return self.mouse_moved(mouse.at, mouse.held),
        }
        true
    }

    fn mouse_pressed(&mut self, button: MouseButton, at: Position, held: Held) {
        // A press anywhere closes a server's description at point (ADR 0138).
        if self.editor.hover().is_some() {
            self.request_redraw();
        }
        self.editor.close_hover();
        // And a float that shows a buffer, as a key of no float's does, and the press then acts
        // beneath (ADR 0193): a press over it is `float_pressed`'s (ADR 0269). One hidden under
        // a prompt or a menu waits for it.
        if self.editor.buffer_float_layout().is_some() && !self.dispatcher.menu_open() {
            self.editor.close_buffer_float();
            self.request_redraw();
        }
        // One button at a time: a press during a drag ends it and begins its own, so a
        // release that never came cannot hold a drag on.
        self.end_drag();
        self.clear_selections();
        // A left press in a gap, or on a divider, drags the edge before it (ADR 0298).
        if button == MouseButton::Left
            && !self.oso_holds_input()
            && let Some(drag) = self.edge_pressed(at)
        {
            self.terminals.pointer.begin(button, drag);
            return;
        }
        // A hidden composer's pill brings it back (ADR 0308, Q6).
        if button == MouseButton::Left && !self.oso_holds_input() && self.pill_pressed(at) {
            self.terminals.pointer.begin(button, Drag::Nothing);
            return;
        }
        // The mark of rows below a transcript's view scrolls it to its end (ADR 0308, as
        // amended).
        if button == MouseButton::Left && !self.oso_holds_input() && self.below_pressed(at) {
            self.terminals.pointer.begin(button, Drag::Nothing);
            return;
        }
        let Some((window, in_text)) = self.window_under(at) else {
            return;
        };
        // `*Spaces*` in the side window takes a left press itself (ADR 0131, step 2b).
        if button == MouseButton::Left && self.sessions_pressed(window, at) {
            self.terminals.pointer.begin(button, Drag::Nothing);
            return;
        }
        let buffer = self.editor.window_by_id(window).map(|w| w.buffer());
        let hosted = buffer.and_then(|buffer| self.terminals.map.get(buffer));
        // While its program reads a password, no report reaches it (the author, 2026-11-14).
        let reports = hosted.is_some_and(|h| h.grid.modes().mouse != oso_term::Mouse::Off)
            && buffer.is_some_and(|buffer| !self.reads_password(buffer));
        let goes = route_press(
            self.oso_holds_input(),
            window == self.editor.tiled().0.id(),
            hosted.is_some(),
            in_text,
            reports,
            held.contains(Held::SHIFT),
            button == MouseButton::Left,
        );
        let drag = match (goes, buffer) {
            (PressGoes::SelectWindow, _) => {
                self.editor.select_window(window);
                // A click into a window counts as the person's command there (ADR 0118, Q9).
                self.editor.note_persons_command();
                self.start_released();
                self.request_redraw();
                Drag::Nothing
            }
            (PressGoes::Point, _) => {
                self.press_point(window, at);
                Drag::Text { window }
            }
            (goes, Some(buffer)) => self.terminal_pressed(goes, window, buffer, (button, at, held)),
            _ => Drag::Nothing,
        };
        self.terminals.pointer.begin(button, drag);
    }

    /// A press of `button` at `at` with `held` on the terminal `buffer` in `window`, that
    /// `goes` there: the cells it begins to select, or the report its program gets. What the
    /// drag that follows does.
    fn terminal_pressed(
        &mut self,
        goes: PressGoes,
        window: WindowId,
        buffer: BufferId,
        (button, at, held): (MouseButton, Position, Held),
    ) -> Drag {
        // Command and a click on a link: the link's, before a report or a selection.
        if button == MouseButton::Left && self.link_pressed(window, buffer, at, held) {
            return Drag::Nothing;
        }
        match goes {
            PressGoes::Selection => {
                if let Some((row, column, ..)) = self.cell_in(window, buffer, at)
                    && let Some(hosted) = self.terminals.map.get_mut(buffer)
                {
                    hosted.grid.select_from(row, column);
                }
                Drag::Select { window, buffer }
            }
            PressGoes::Report => {
                let cell = self.cell_in(window, buffer, at);
                self.report(
                    buffer,
                    cell,
                    held,
                    PointerAction::Press(term_button(button)),
                );
                Drag::Report {
                    window,
                    buffer,
                    last: cell,
                }
            }
            _ => Drag::Nothing,
        }
    }

    fn mouse_released(&mut self, button: MouseButton, at: Position, held: Held) {
        let Some(drag) = self.terminals.pointer.released(button) else {
            return;
        };
        if !self.drag_goes_on(drag) {
            self.end_drag();
            return;
        }
        self.terminals.pointer.take_drag();
        match drag {
            // As ghostel's: copy mode, with the cells dragged over as its region (ADR 0203).
            Drag::Select { window, buffer } => {
                let _ = self.select_to(window, buffer, at);
                self.copy_dragged(window, buffer);
            }
            Drag::Report { window, buffer, .. } => {
                let cell = self.cell_in(window, buffer, at);
                self.report(
                    buffer,
                    cell,
                    held,
                    PointerAction::Release(term_button(button)),
                );
            }
            // The region stays, and nothing is copied (ADR 0269); an edge stays where it went.
            Drag::Text { .. } | Drag::Edge(_) | Drag::Nothing => {}
        }
    }

    /// A press clears the cells any terminal's drag selected.
    fn clear_selections(&mut self) {
        let mut cleared = false;
        for (_, hosted) in self.terminals.map.iter_mut() {
            cleared |= hosted.grid.clear_selection();
        }
        if cleared {
            self.request_redraw();
        }
    }

    /// Returns whether the move did anything.
    fn mouse_moved(&mut self, at: Position, held: Held) -> bool {
        if let Some((_, drag)) = self.terminals.pointer.pressed
            && !self.drag_goes_on(drag)
        {
            self.end_drag();
            return true;
        }
        match self.terminals.pointer.pressed {
            Some((_, Drag::Select { window, buffer })) => self.select_to(window, buffer, at),
            Some((_, Drag::Text { window })) => self.drag_text(window, at),
            Some((button, Drag::Report { window, buffer, .. })) => {
                let cell = self.cell_in(window, buffer, at);
                let went =
                    self.report(buffer, cell, held, PointerAction::Motion) != Reported::Skipped;
                if went {
                    let last = cell;
                    self.terminals.pointer.pressed = Some((
                        button,
                        Drag::Report {
                            window,
                            buffer,
                            last,
                        },
                    ));
                }
                went
            }
            Some((button, Drag::Edge(edge))) => self.drag_edge(button, edge, at),
            Some((_, Drag::Nothing)) => false,
            // With no button held, only for a program that asked for every motion (1003), in
            // the selected window, under the pointer.
            None => {
                let window = self.editor.tiled().0.id();
                let buffer = self.editor.tiled().0.buffer();
                self.link_hovered(window, buffer, at, held);
                let wants = self.wants_every_motion(buffer)
                    && !held.contains(Held::SHIFT)
                    && !self.oso_holds_input()
                    && (self.window_under(at)).is_some_and(|(w, inside)| w == window && inside);
                let cell = if wants {
                    self.cell_in(window, buffer, at)
                } else {
                    None
                };
                self.report(buffer, cell, held, PointerAction::Motion) != Reported::Skipped
            }
        }
    }

    /// Whether a drag begun as `drag` may go on: its window is still the one selected, the
    /// buffer float's while it shows, oso holds no input, and a program getting reports reads
    /// no password. A key may have selected another window or opened a prompt while the button
    /// was held.
    fn drag_goes_on(&self, drag: Drag) -> bool {
        let (window, reporting) = match drag {
            Drag::Nothing => return true,
            // An edge's drag selects no window: it goes on while oso holds no input.
            Drag::Edge(_) => return !self.oso_holds_input(),
            Drag::Select { window, .. } | Drag::Text { window } => (window, None),
            Drag::Report { window, buffer, .. } => (window, Some(buffer)),
        };
        window == self.dragged_window()
            && !self.oso_holds_input()
            && reporting.is_none_or(|buffer| !self.reads_password(buffer))
    }

    /// Ends the drag going on, if any, with no copy: the window lost the focus, another
    /// press came, or the drag may not go on. A program that got the press gets its release
    /// where its last report went, so neither it nor the terminal's thread holds the button,
    /// unless it now reads a password.
    pub(in crate::app) fn end_drag(&mut self) {
        let Some((button, drag)) = self.terminals.pointer.take_drag() else {
            return;
        };
        if let Drag::Report { buffer, last, .. } = drag
            && !self.reads_password(buffer)
        {
            let release = PointerAction::Release(term_button(button));
            self.report(buffer, last, self.modifiers, release);
        }
    }

    /// Whether the terminal `buffer` runs a program that asked for every motion (1003), and
    /// reads no password.
    fn wants_every_motion(&self, buffer: BufferId) -> bool {
        (self.terminals.map.get(buffer)).is_some_and(|h| {
            h.terminal.is_some() && h.grid.modes().mouse == oso_term::Mouse::Motion
        }) && !self.reads_password(buffer)
    }

    /// Whether oso holds input from terminals now, as it holds keys: see
    /// `Dispatcher::holds_the_mouse`, and a composition.
    pub(in crate::app) fn oso_holds_input(&self) -> bool {
        self.dispatcher.holds_the_mouse(&self.editor) || self.composing()
    }

    /// Whether the terminal `buffer`'s program reads a password, or the buffer is gone or
    /// secret: no mouse report or wheel arrow goes to it then (ADR 0120, Q17).
    pub(super) fn reads_password(&self, buffer: BufferId) -> bool {
        self.editor
            .buffer(buffer)
            .is_none_or(|b| b.is_secret() || reads_a_password(b))
    }

    /// The tiled window under the pointer `at`, and whether `at` is over its text; `None`
    /// before the window opens.
    fn window_under(&self, at: Position) -> Option<(WindowId, bool)> {
        let view = self.view.as_ref()?;
        let grid = view.render_state.pixel_grid();
        // Through the window's own grid under cards (ADR 0298).
        let cell = self.editor.frame().cell_at(grid, at.x, at.y);
        let window = self.editor.wheel_window(cell);
        let text = self
            .editor
            .frame()
            .regions(window)
            .map(|regions| regions.text);
        let in_text = cell.zip(text).is_some_and(|((row, column), text)| {
            (text.row..text.row + text.rows).contains(&row)
                && (text.column..text.column + text.columns).contains(&column)
        });
        Some((window, in_text))
    }

    /// A left press at `at` on the text of `window`, a text buffer's: selects the window, and
    /// moves point to the cell under it as a plain motion (ADR 0183), on the row whose pixels
    /// hold it (ADR 0246).
    fn press_point(&mut self, window: WindowId, at: Position) {
        let grid = self
            .view
            .as_ref()
            .map(|view| view.render_state.pixel_grid());
        let text = self
            .editor
            .frame()
            .regions(window)
            .map(|regions| regions.text);
        let selected = window == self.editor.tiled().0.id();
        // Read from the rows drawn now, before selecting lays the frame out again.
        let inside = grid.zip(text).and_then(|(grid, text)| {
            let grid = text_grid(&self.editor, grid, (window, text));
            text_place(grid, text, at)
        });
        let moved = inside.is_some_and(|(y, x)| self.editor.click_point(window, y, x));
        if !selected {
            self.editor.select_window(window);
            self.start_released();
            if moved {
                // So that the other window of a review's pair follows, as after a key.
                self.editor.follow_cursor();
            }
        }
        // A click into a window counts as the person's command there (ADR 0118, Q9).
        self.editor.note_persons_command();
        self.request_redraw();
    }

    /// Whether the pointer `at` is over the buffer float's panel, while it shows.
    fn over_buffer_float(&self, at: Position) -> bool {
        let cell = (self.view.as_ref())
            .map(|view| {
                float_grid(
                    &self.editor,
                    view.render_state.pixel_grid(),
                    FloatFamily::View,
                )
            })
            .and_then(|grid| grid.cell_at(at.x, at.y));
        crate::app::input::over(self.editor.buffer_float_layout(), cell)
    }

    /// The cell of the terminal `buffer`'s screen under `at` in `window`, kept inside its
    /// text and its screen as a drag past them is, and `at` in pixels from the screen's top
    /// left, at least 0: `(row, column, x, y)`.
    pub(super) fn cell_in(&self, window: WindowId, buffer: BufferId, at: Position) -> Option<At> {
        let view = self.view.as_ref()?;
        let text = self.terminal_text(window)?;
        let size = self.terminals.map.get(buffer)?.grid.size()?;
        let metrics = view.render_state.cell_metrics();
        let grid = text_grid(&self.editor, view.render_state.pixel_grid(), (window, text));
        let [left, top] = grid.cell(
            i64::try_from(text.row).ok()?,
            i64::try_from(text.column).ok()?,
        );
        let x = (at.x - f64::from(left)).max(0.0);
        let y = (at.y - f64::from(top)).max(0.0);
        let rows = text.rows.min(usize::from(size.rows));
        let columns = text.columns.min(usize::from(size.columns));
        let index = |pixels: f64, per: f32, cells: usize| {
            let cell = whole(pixels / f64::from(per).max(1.0));
            u16::try_from(cell.min(cells.saturating_sub(1))).unwrap_or(u16::MAX)
        };
        let row = index(y, metrics.height, rows);
        let column = index(x, metrics.width, columns);
        let pixel = |p: f64| u32::try_from(whole(p)).unwrap_or(u32::MAX);
        Some((row, column, pixel(x), pixel(y)))
    }

    /// Sends the program in `buffer` the pointer at `cell` (`cell_in`'s) doing `action`. A
    /// motion goes once per cell.
    pub(super) fn report(
        &mut self,
        buffer: BufferId,
        cell: Option<At>,
        held: Held,
        action: PointerAction,
    ) -> Reported {
        let Some((row, column, x, y)) = cell else {
            return Reported::Skipped;
        };
        let pointer = &mut self.terminals.pointer;
        if action == PointerAction::Motion {
            if pointer.reported == Some((buffer, row, column)) {
                return Reported::Skipped;
            }
            pointer.reported = Some((buffer, row, column));
        }
        let Some(terminal) = (self.terminals.map.get(buffer)).and_then(|h| h.terminal.as_ref())
        else {
            return Reported::Skipped;
        };
        let modifiers = crate::keys::modifiers(held);
        let sent = terminal.send_pointer(Pointer {
            action,
            column,
            row,
            x,
            y,
            modifiers,
        });
        if sent.is_err() {
            self.editor
                .message("The terminal's input is full; mouse dropped");
            return Reported::Full;
        }
        // A button is the person's input, for the program's clipboard writes (ADR 0120, Q8).
        if let Some(hosted) = self.terminals.map.get_mut(buffer) {
            hosted
                .program_copy
                .pointer(action, std::time::Instant::now());
        }
        Reported::Sent
    }

    /// Moves the selection's end in the terminal `buffer` to the cell under `at`. Returns
    /// whether that changed what is drawn.
    fn select_to(&mut self, window: WindowId, buffer: BufferId, at: Position) -> bool {
        let Some((row, column, ..)) = self.cell_in(window, buffer, at) else {
            return false;
        };
        let moved = (self.terminals.map.get_mut(buffer))
            .is_some_and(|hosted| hosted.grid.select_to(row, column));
        if moved {
            self.request_redraw();
        }
        moved
    }

    /// Clears the selection of the terminal `buffer`, as a key sent to it does.
    pub(in crate::app) fn clear_terminal_selection(&mut self, buffer: BufferId) {
        if let Some(hosted) = self.terminals.map.get_mut(buffer)
            && hosted.grid.clear_selection()
        {
            self.request_redraw();
        }
    }

    /// Asks the window for the pointer's moves with no button held only while the selected
    /// window's program wants every motion (mode 1003), or its terminal shows a link, which
    /// Command and the pointer show (`link`), so that it otherwise costs nothing.
    pub(in crate::app) fn want_pointer_motion(&mut self) {
        let buffer = self.editor.tiled().0.buffer();
        let wanted = self.wants_every_motion(buffer) || self.hovers_for_links(buffer);
        if wanted != self.terminals.pointer.motion
            && let Some(view) = &self.view
        {
            view.window.set_pointer_motion(wanted);
            self.terminals.pointer.motion = wanted;
        }
    }
}

impl super::Host {
    /// Whether a mouse button is held over oso: a drag or a click goes on, and the agent
    /// channel waits for it as for a key sequence (ADR 0085).
    pub(in crate::app) fn button_held(&self) -> bool {
        self.pointer.pressed.is_some()
    }
}

/// oso-term's button for the platform's.
fn term_button(button: MouseButton) -> Button {
    match button {
        MouseButton::Left => Button::Left,
        MouseButton::Middle => Button::Middle,
        MouseButton::Right => Button::Right,
    }
}

mod edge;
mod float;
mod link;
mod place;
mod popup;
mod route;
#[cfg(test)]
mod tests;
