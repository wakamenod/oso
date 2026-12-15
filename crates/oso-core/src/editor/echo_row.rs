//! Which prompt reads on the echo row (ADR 0315, Q7): while the selected window shows a web
//! page, the person's own ask of one row with no list, so that no float covers the page and
//! freezes it into a snapshot. Until floats can be drawn over a live page, it reads there as
//! isearch does; a request, a list, a draft or a date stays a float.
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use super::Editor;
use crate::minibuffer::{self, Kind, Prompt, PromptLayout};

impl Editor {
    /// Whether the innermost prompt reads on the echo row, not in a float (ADR 0315, Q7).
    pub fn prompt_on_echo_row(&self) -> bool {
        (self.prompt_layout.as_ref()).is_some_and(|layout| layout.anchor == self.frame.echo)
    }

    /// Where `prompt` reads on the echo row with `message`, if it does: an ask of the person's
    /// own, a text, a number, a passphrase or a question with no list and a label one row
    /// holds, while the selected window shows a page and no buffer float is open.
    pub(super) fn echo_row_layout(
        &self,
        prompt: &Prompt,
        message: Option<&str>,
    ) -> Option<PromptLayout> {
        let one_row = matches!(
            prompt.kind,
            Kind::Text { .. } | Kind::Number { .. } | Kind::Passphrase | Kind::Question { .. }
        ) && prompt.candidates().is_none()
            && !prompt.low;
        let own = !prompt.from_agent() && self.prompt_source(prompt.id).is_none();
        let page = self.buffer_float.is_none() && self.tiled().1.is_page();
        if !(one_row && own && page) {
            return None;
        }
        let label = self.shown_label(prompt);
        minibuffer::echo_row::layout(self.frame.echo, label, prompt.kind, message)
    }
}

#[cfg(test)]
mod tests {
    use crate::buffer::Buffer;
    use crate::editor::Editor;
    use crate::frame::FrameSize;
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
