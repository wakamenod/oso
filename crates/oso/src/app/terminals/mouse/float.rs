//! The mouse over the buffer float (ADR 0269): a press over it is its own, acts in it as in a
//! tiled window, and reaches nothing beneath it. On a text buffer's text a left press moves
//! point and a drag selects the region; the floating terminal takes it as a tiled terminal
//! does (ADR 0120, Q6), its drag's release entering copy mode in the float (ADR 0268); a
//! page's view takes it itself, and oso only hears of it (ADR 0253); on the picture viewer's
//! sides a left press turns it, and on its picture does nothing (ADR 0325). A
//! drag in a text buffer's text, tiled or floating, keeps to the rows and the columns it
//! shows.
//!
//! Must not depend on: how a frame is drawn, beyond the size of a cell and where a window's
//! text is.

use oso_core::frame::{CellRect, PixelGrid};
use oso_core::window::WindowId;
use oso_platform::window::{Held, MouseButton, Position};

use super::super::super::App;
use super::place::drag_place;
use super::place::text_place;
use super::{Drag, PressGoes, route_press};
use crate::app::cards::{buffer_float_grid, text_grid};
use crate::app::draw::picture_side;

impl App {
    /// Whether the pointer `at` is over the buffer float, while it shows and no menu hides it.
    pub(super) fn over_shown_float(&self, at: Position) -> bool {
        !self.dispatcher.menu_open() && self.over_buffer_float(at)
    }

    /// A press of `button` at `at` with `held` over the buffer float, which it keeps open:
    /// on a text buffer's text a left press without Shift moves point there and begins a drag
    /// that selects the region; on the floating terminal it goes as on a tiled one, selected;
    /// on a page, nothing more. Nothing beneath sees it.
    pub(super) fn float_pressed(&mut self, button: MouseButton, at: Position, held: Held) {
        self.press_ends_isearch(button);
        // One button at a time, as `mouse_pressed` keeps them.
        self.end_drag();
        self.clear_selections();
        let (window, buffer) = {
            let (window, _) = self.editor.current();
            (window.id(), window.buffer())
        };
        if self
            .editor
            .buffer(buffer)
            .is_none_or(|shown| shown.is_page())
        {
            return;
        }
        let Some((text, grid)) = self.float_text().zip(self.grid()) else {
            return;
        };
        let grid = buffer_float_grid(&self.editor, grid);
        if self.viewer_shows(buffer) {
            let side = (grid.cell_at(at.x, at.y)).and_then(|cell| picture_side(text, cell));
            if let Some(steps) = side.filter(|_| button == MouseButton::Left) {
                self.turn_viewer(steps);
            }
            self.terminals.pointer.begin(button, Drag::Nothing);
            return;
        }
        let in_text = grid.cell_at(at.x, at.y).is_some_and(|(row, column)| {
            (text.row..text.row + text.rows).contains(&row)
                && (text.column..text.column + text.columns).contains(&column)
        });
        let hosted = self.terminals.map.get(buffer);
        let reports = hosted.is_some_and(|h| h.grid.modes().mouse != oso_term::Mouse::Off)
            && !self.reads_password(buffer);
        let goes = route_press(
            self.oso_holds_input(),
            true,
            hosted.is_some(),
            in_text,
            reports,
            held.contains(Held::SHIFT),
            button == MouseButton::Left,
        );
        let drag = match goes {
            PressGoes::Point => {
                if let Some((y, x)) = text_place(grid, text, at) {
                    self.editor.click_point(window, y, x);
                }
                // A click into a window counts as the person's command there (ADR 0118, Q9).
                self.editor.note_persons_command();
                self.request_redraw();
                Drag::Text { window }
            }
            PressGoes::Selection | PressGoes::Report => {
                self.terminal_pressed(goes, window, buffer, (button, at, held))
            }
            _ => Drag::Nothing,
        };
        self.terminals.pointer.begin(button, drag);
    }

    /// The window a drag goes on in: the buffer float's while it shows and no menu hides it,
    /// else the selected tiled window.
    pub(super) fn dragged_window(&self) -> WindowId {
        if self.editor.buffer_float_layout().is_some() && !self.dispatcher.menu_open() {
            self.editor.current().0.id()
        } else {
            self.editor.tiled().0.id()
        }
    }

    /// A drag in the text of `window` went to `at`: point follows it, kept to the rows and the
    /// columns the window shows, with the region from where the press put it (ADR 0269).
    /// Returns whether that changed what is drawn.
    pub(super) fn drag_text(&mut self, window: WindowId, at: Position) -> bool {
        let text = if self.editor.current().0.id() == window && self.float_text().is_some() {
            self.float_text()
        } else {
            self.editor
                .frame()
                .regions(window)
                .map(|regions| regions.text)
        };
        let Some((y, x)) = (self.grid().zip(text)).and_then(|(grid, text)| {
            let grid = text_grid(&self.editor, grid, (window, text));
            drag_place(grid, text, at)
        }) else {
            return false;
        };
        let moved = self.editor.drag_point(window, y, x);
        if moved {
            self.request_redraw();
        }
        moved
    }

    /// The cells the buffer float's text takes, while it shows.
    fn float_text(&self) -> Option<CellRect> {
        Some(self.editor.buffer_float_layout()?.inner)
    }

    /// The frame's pixel grid, once the window is open.
    pub(super) fn grid(&self) -> Option<PixelGrid> {
        Some(self.view.as_ref()?.render_state.pixel_grid())
    }
}
