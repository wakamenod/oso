//! What a native session's request's line draws behind its text (ADR 0180, ADR 0182): the bar beside
//! each of its rows (ADR 0353), and a chip behind each key of oso's.
//! A chip is where the highlights say oso's keys are, which only `sessions::native::request` gives, and
//! only to oso's own words: what Claude's text holds is never looked at.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::buffer::Mode;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::syntax::Highlight;
use oso_core::window::{DockSlot, Screen, WindowId};
use oso_render::Face;

use super::chip::chip;

/// The face docked window `id` is drawn over, if it is one: a line's own, and the
/// float's for the others (ADR 0170).
pub(super) fn dock_face(editor: &Editor, id: WindowId) -> Option<Face> {
    let (_, slot) = editor.window_by_id(id)?.docked()?;
    match slot {
        DockSlot::Request => Some(Face::Request),
        DockSlot::Strip | DockSlot::Composer => Some(Face::Float),
    }
}

/// What a request's line fills behind its text, kept from frame to frame.
#[derive(Default)]
pub(super) struct RequestFills {
    /// Its rows, which its bar is beside.
    pub(super) bar: Vec<CellRect>,
    pub(super) keys: Vec<CellRect>,
}

impl RequestFills {
    /// Fills in what window `id`, as `screen` shows it, draws behind a line, if it shows one,
    /// which has no band of the current line's, `band`.
    pub(super) fn fill(
        &mut self,
        editor: &Editor,
        (id, screen): (WindowId, &Screen),
        band: &mut Vec<CellRect>,
    ) {
        self.bar.clear();
        self.keys.clear();
        let Some(buffer) = (editor.window_by_id(id))
            .and_then(|window| editor.buffer(window.buffer()))
            .filter(|buffer| buffer.mode() == Mode::Request)
        else {
            return;
        };
        band.clear();
        let Some(regions) = editor.regions(id) else {
            return;
        };
        let text = regions.text;
        self.bar.push(text);
        let Some(highlights) = buffer.highlights() else {
            return;
        };
        let display = buffer.display();
        for (index, row) in screen.rows().iter().take(text.rows).enumerate() {
            // A block's rows below a line hold no text (ADR 0250).
            if row.block.is_some() {
                continue;
            }
            // The buffer line the row is of, folded or not (ADR 0229).
            let line = buffer.text().offset_to_point(row.start).row;
            let (start, end) = (buffer.text().line_start(line), buffer.text().line_end(line));
            for (bytes, highlight) in highlights.runs(start..end) {
                if highlight != Some(Highlight::KeyChip) {
                    continue;
                }
                let column = |offset| display.offset_to_display_point(offset).column;
                let columns = column(bytes.start)..column(bytes.end);
                self.keys.extend(chip(text, screen, (index, row), columns));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use oso_core::frame::FrameSize;
    use oso_core::syntax::Highlights;

    use super::*;

    #[test]
    fn a_requests_line_has_a_bar_beside_every_row_and_a_chip_on_its_main_key() {
        use crate::sessions::native::request::line::{Point, Says, line};
        use crate::sessions::native::request::{Block, Request};
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 40,
        });
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let id = editor.add_internal_buffer("*request: s*", Mode::Request);
        let input = serde_json::json!({"command": "ls"});
        let block = Block::call("Bash", Some(&input), std::time::Instant::now());
        let request = Request::new(block);
        let mut fill = |answers, width| {
            let says = Says {
                point: Point::Line,
                answers,
                titled: false,
                refused: None,
            };
            let line = line(&request.block, &request.reading, says, width);
            editor.set_internal_text(id, &line.shown.text);
            let mut highlights = Highlights::new(line.shown.text.len());
            for (range, face) in &line.shown.faces {
                highlights.replace(range.clone(), [(range.len(), Some(face.highlight()))]);
            }
            let _ = editor.set_internal_highlights(id, highlights);
            editor.set_dock(host, DockSlot::Request, Some(id));
            let window = editor.dock_window(host, DockSlot::Request).unwrap();
            let text = editor.regions(window).unwrap().text;
            let mut screen = Screen::default();
            editor.screen_of(window, &mut screen);
            let (mut fills, mut band) = (RequestFills::default(), vec![text]);
            fills.fill(&editor, (window, &screen), &mut band);
            assert!(band.is_empty(), "no current line's band");
            assert_eq!(fills.bar, [text]);
            assert_eq!(dock_face(&editor, window), Some(Face::Request));
            (line.rows, text.rows, fills.keys.len())
        };
        let mut most = 0;
        for width in 20..=40 {
            let (rows, beside, keys) = fill(true, width);
            assert_eq!((beside, keys), (rows, 1), "{width}: the main key's");
            // Dim, no key has a chip.
            assert_eq!(fill(false, width), (rows, rows, 0));
            most = most.max(rows);
        }
        assert!(most > 2);
    }
}
