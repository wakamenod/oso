//! Which prompt reads on the echo row (ADR 0315, Q7): while the selected window shows a web
//! page, the person's own ask of one row with no list, so that no float covers the page and
//! freezes it into a snapshot. Until floats can be drawn over a live page, it reads there as
//! isearch does; a request, a list, a draft or a date stays a float. Under `[ui] messages =
//! "toast"`, it reads on the page's ask line, at the page's bottom (ADR 0323, section 4).
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use super::Editor;
use crate::frame::CellRect;
use crate::minibuffer::{self, Kind, Prompt, PromptLayout};

/// The cells the ask line's panel takes at each side of it, as the search card's does.
const SIDE: usize = 2;

impl Editor {
    /// Whether the innermost prompt reads on the selected page's ask line (ADR 0323).
    pub fn prompt_on_ask_line(&self) -> bool {
        (self.prompt_layout.as_ref()).is_some_and(|layout| Some(layout.anchor) == self.ask_line())
    }

    /// The cells of the selected page's ask line, its panel a column wider at each side: the
    /// bottom row of the page, under toasts and while no buffer float is open.
    pub(super) fn ask_line(&self) -> Option<CellRect> {
        if !self.toasts || self.buffer_float.is_some() || !self.tiled().1.is_page() {
            return None;
        }
        let text = self.tiled_regions().text;
        (text.rows > 0 && text.columns > 2 * SIDE).then(|| CellRect {
            row: text.row + text.rows - 1,
            column: text.column + SIDE,
            rows: 1,
            columns: text.columns - 2 * SIDE,
        })
    }

    /// Whether the innermost prompt reads on the echo row, not in a float (ADR 0315, Q7).
    pub fn prompt_on_echo_row(&self) -> bool {
        (self.prompt_layout.as_ref()).is_some_and(|layout| layout.anchor == self.frame.echo)
    }

    /// Where `prompt` reads on one row with `message`, if it does: an ask of the person's own, a
    /// text, a number, a passphrase or a question with no list and a label one row holds, while
    /// the selected window shows a page and no buffer float is open. On the page's ask line
    /// under toasts, and otherwise on the echo row.
    pub(super) fn echo_row_layout(
        &self,
        prompt: &Prompt,
        message: Option<&str>,
    ) -> Option<PromptLayout> {
        let one_row = matches!(
            prompt.kind,
            Kind::Text { .. }
                | Kind::Number { .. }
                | Kind::Passphrase
                | Kind::Question { .. }
                | Kind::Keyed { .. }
        ) && prompt.candidates().is_none()
            && !prompt.low;
        let own = !prompt.from_agent() && self.prompt_source(prompt.id).is_none();
        let page = self.buffer_float.is_none() && self.tiled().1.is_page();
        if !(one_row && own && page) {
            return None;
        }
        let label = self.shown_label(prompt);
        match self.ask_line() {
            Some(line) => minibuffer::echo_row::on_line(line, label, prompt.kind, message),
            None => minibuffer::echo_row::layout(self.frame.echo, label, prompt.kind, message),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::buffer::Buffer;
    use crate::display_map::Preedit;
    use crate::editor::Editor;
    use crate::frame::{CellRect, FrameSize, PixelGrid, WindowLine};
    use crate::minibuffer::Kind;

    const TEXT: Kind = Kind::Text { history: None };

    fn editor() -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
        editor.set_frame_size(FrameSize {
            rows: 40,
            columns: 120,
        });
        editor
    }

    #[test]
    fn a_one_row_ask_over_a_selected_page_reads_on_the_echo_row() {
        let mut editor = editor();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        editor.open_prompt("Find in page: ", TEXT).unwrap();
        assert!(editor.prompt_on_echo_row());
        let layout = editor.prompt_layout().unwrap();
        let echo = editor.frame().echo;
        assert_eq!((layout.anchor, layout.regions.outer), (echo, echo));
        assert_eq!(layout.input.row, echo.row);
        // The prompt's window is as wide as its answer.
        assert_eq!(
            editor.current().0.size().columns,
            layout.input.columns,
            "{layout:?}"
        );
        // And on the echo row's grid.
        assert_eq!(
            editor.selected_origin(),
            editor.frame().origin_at(echo.row, echo.column)
        );
        // A question of the person's own reads there too, and a prompt nested in it.
        editor
            .ask("Lend the page? (y or n)", "keyboard-quit")
            .unwrap();
        assert!(editor.prompt_on_echo_row());
        editor.quit();
        assert!(editor.prompt_on_echo_row(), "the find's again");
        editor.quit();
        assert!(!editor.prompt_on_echo_row());
    }

    /// Under toasts, on the page's bottom row, its answer's window as wide as its cells and on
    /// the page's own grid, where the input method's candidates go (ADR 0323, section 4).
    #[test]
    fn under_toasts_a_one_row_ask_reads_on_the_page_s_ask_line() {
        let mut editor = editor();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        editor.open_prompt("Find in page: ", TEXT).unwrap();
        assert!(!editor.prompt_on_ask_line(), "under echo, on the echo row");
        // A setting that changes while it reads moves it.
        editor.set_toasts(true);
        assert!(editor.prompt_on_ask_line() && !editor.prompt_on_echo_row());
        let text = editor.tiled_regions().text;
        let layout = editor.prompt_layout().unwrap().clone();
        let line = CellRect {
            row: text.row + text.rows - 1,
            column: text.column + 2,
            rows: 1,
            columns: text.columns - 4,
        };
        assert_eq!((layout.anchor, layout.regions.outer), (line, line));
        assert_eq!(editor.current().0.size().columns, layout.input.columns);
        let origin = editor.frame().origin_at(text.row, text.column);
        assert_eq!(editor.selected_origin(), origin);
        // The input method's cursor is in the answer's cells, and what it composes starts there.
        let grid = PixelGrid::new(8.0, 16.0);
        editor.set_pixel_grid(grid);
        let cell = CellRect {
            columns: 1,
            ..layout.input
        };
        assert_eq!(editor.cursor_area(grid), Some(grid.rect(cell)));
        editor.set_preedit(Some(Preedit::new("ほん".into(), None)));
        let first = editor.preedit_layout(grid, &mut Vec::new());
        assert_eq!(first, Some(grid.rect(cell)));
        editor.set_preedit(None);
        editor.set_toasts(false);
        assert!(editor.prompt_on_echo_row(), "back on the echo row");
    }

    /// A narrow page has the line too, as a float would freeze it, but for a question it would
    /// cut; what is no one-row ask over a page stays a float under toasts too.
    #[test]
    fn under_toasts_a_narrow_page_has_the_line_and_other_prompts_stay_floats() {
        let mut editor = editor();
        editor.set_window_line(WindowLine::Header);
        editor.set_toasts(true);
        editor.open_prompt("Go to line: ", TEXT).unwrap();
        assert!(!editor.prompt_on_ask_line(), "no page");
        editor.quit();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        editor
            .open_prompt("Open: ", Kind::Complete { history: "x" })
            .unwrap();
        assert!(!editor.prompt_on_ask_line(), "a list");
        editor.quit();
        editor.open_prompt("Find in page: ", TEXT).unwrap();
        assert!(editor.prompt_on_ask_line());
        editor.quit();
        editor.set_frame_size(FrameSize {
            rows: 40,
            columns: 24,
        });
        editor.open_prompt("Find in page: ", TEXT).unwrap();
        assert!(editor.prompt_on_ask_line() && !editor.prompt_on_echo_row());
        // The input method's cells are the answer's, past the cut label.
        let grid = PixelGrid::new(8.0, 16.0);
        editor.set_pixel_grid(grid);
        let input = editor.prompt_layout().unwrap().input;
        let area = editor.cursor_area(grid).unwrap();
        assert_eq!(area.x, grid.cell(0, input.column as i64)[0]);
        assert_eq!(input.row, 39, "the frame's last row is the page's");
        editor.quit();
        editor.ask("Lend it?", "keyboard-quit").unwrap();
        assert!(editor.prompt_on_ask_line(), "a question it holds whole");
        editor.quit();
        let long = "Lend example.com to the agent?";
        editor.ask(long, "keyboard-quit").unwrap();
        assert!(!editor.prompt_on_ask_line(), "a question it would cut");
        assert!(!editor.prompt_layout().unwrap().label_cut);
    }

    #[test]
    fn a_prompt_over_a_window_that_is_no_page_or_a_list_or_a_long_label_is_a_float() {
        let mut editor = editor();
        editor.open_prompt("Go to line: ", TEXT).unwrap();
        assert!(!editor.prompt_on_echo_row(), "no page");
        editor.quit();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        editor
            .open_prompt("Open: ", Kind::Complete { history: "x" })
            .unwrap();
        assert!(!editor.prompt_on_echo_row(), "a list");
        editor.quit();
        editor.open_prompt("word ".repeat(30), TEXT).unwrap();
        assert!(!editor.prompt_on_echo_row(), "a label of more than a row");
        editor.quit();
        editor.open_prompt("Draft: ", Kind::Draft).unwrap();
        assert!(!editor.prompt_on_echo_row(), "a draft");
    }

    #[test]
    fn a_request_over_a_selected_page_stays_a_float() {
        let mut editor = editor();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        let prompt = editor
            .open_prompt("Page example.com says: Answer: ", TEXT)
            .unwrap();
        assert!(editor.prompt_on_echo_row());
        editor.set_prompt_source(prompt, "Page example.com", "Page example.com says: ");
        assert!(
            !editor.prompt_on_echo_row(),
            "its asker's chip needs an edge"
        );
    }
}
