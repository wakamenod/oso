//! What a native session's card and a request's line draw behind their text (ADR 0180, ADR 0182):
//! the band behind a card's title row, the bar beside each row of a line (ADR 0353), and a chip behind each key of oso's.
//! A band and a chip are where the highlights say oso's words and keys are, which only
//! `sessions::native::card` and `sessions::native::request` give, and only to oso's own words: what
//! Claude's text holds is never looked at.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::buffer::Mode;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::syntax::Highlight;
use oso_core::window::{DockSlot, Screen, WindowId};
use oso_render::Face;

use super::chip::chip;

/// The face docked window `id` is drawn over, if it is one: a card's or a line's own, and the
/// float's for the others (ADR 0170).
pub(super) fn dock_face(editor: &Editor, id: WindowId) -> Option<Face> {
    let (_, slot) = editor.window_by_id(id)?.docked()?;
    match slot {
        DockSlot::Card => Some(Face::Card),
        DockSlot::Strip | DockSlot::Composer => Some(Face::Float),
    }
}

/// What a card fills behind its text, kept from frame to frame.
#[derive(Default)]
pub(super) struct CardFills {
    pub(super) title: Vec<CellRect>,
    /// A request's line's rows, which its bar is beside.
    pub(super) bar: Vec<CellRect>,
    pub(super) keys: Vec<CellRect>,
}

impl CardFills {
    /// Fills in what window `id`, as `screen` shows it, draws behind a card or a line, if it shows one,
    /// which has no band of the current line's, `band`.
    pub(super) fn fill(
        &mut self,
        editor: &Editor,
        (id, screen): (WindowId, &Screen),
        band: &mut Vec<CellRect>,
    ) {
        self.title.clear();
        self.bar.clear();
        self.keys.clear();
        let Some(buffer) = (editor.window_by_id(id))
            .and_then(|window| editor.buffer(window.buffer()))
            .filter(|buffer| matches!(buffer.mode(), Mode::Card | Mode::Request))
        else {
            return;
        };
        band.clear();
        let Some(regions) = editor.regions(id) else {
            return;
        };
        let text = regions.text;
        let line_of = buffer.mode() == Mode::Request;
        if line_of {
            self.bar.push(text);
        }
        let (display, highlights) = (buffer.display(), buffer.highlights());
        for (index, row) in screen.rows().iter().take(text.rows).enumerate() {
            // A block's rows below a line hold no text and take no band (ADR 0250).
            if row.block.is_some() {
                continue;
            }
            // The buffer line the row is of, folded or not (ADR 0229).
            let line = buffer.text().offset_to_point(row.start).row;
            let on_row = CellRect {
                row: text.row + index,
                rows: 1,
                ..text
            };
            let Some(highlights) = highlights else {
                // Highlighting off: a card's title row has its band.
                if line == 0 && !line_of {
                    self.title.push(on_row);
                }
                continue;
            };
            let (start, end) = (buffer.text().line_start(line), buffer.text().line_end(line));
            // A card's title row has its band, and a line is on the ground alone.
            if line == 0 && !line_of {
                self.title.push(on_row);
            }
            for (bytes, highlight) in highlights.runs(start..end) {
                if highlight != Some(Highlight::CardKey) {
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
    use crate::sessions::native::card::{Card, Question};

    #[test]
    fn a_cards_title_has_a_band_and_only_osos_keys_have_chips() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let id = editor.add_internal_buffer("*card: s*", Mode::Card);
        // Claude's text says what a card's keys say.
        let card = Card::Plan {
            plan: " y  approve   n  no".into(),
            cut: false,
        };
        let shown = Question::new(card).shown(80, 12);
        editor.set_internal_text(id, &shown.text);
        let mut highlights = Highlights::new(shown.text.len());
        for (range, face) in &shown.faces {
            highlights.replace(range.clone(), [(range.len(), Some(face.highlight()))]);
        }
        let _ = editor.set_internal_highlights(id, highlights);
        editor.set_dock(host, DockSlot::Card, Some(id));
        let window = editor.dock_window(host, DockSlot::Card).unwrap();
        let text = editor.regions(window).unwrap().text;
        let mut screen = Screen::default();
        editor.screen_of(window, &mut screen);
        let (mut fills, mut band) = (CardFills::default(), vec![text]);
        fills.fill(&editor, (window, &screen), &mut band);
        assert!(band.is_empty(), "no current line's band");
        assert_eq!(fills.title.len(), 1);
        assert_eq!(
            (fills.title[0].row, fills.title[0].columns),
            (text.row, text.columns)
        );
        let keys: Vec<_> = (fills.keys.iter())
            .map(|r| (r.row - text.row, r.column - text.column, r.columns))
            .collect();
        // `╰─  y  approve  a  accept edits …`: each key's cells with a space on each side.
        assert_eq!(keys[..2], [(2, 3, 3), (2, 15, 3)]);
        assert_eq!(keys.len(), 7, "each key of a plan's card: {keys:?}");
        assert!(keys.iter().all(|(row, ..)| *row == 2), "{keys:?}");
        // Another window draws none.
        let tree = editor.window().id();
        fills.fill(&editor, (tree, &screen), &mut Vec::new());
        assert!(fills.title.is_empty() && fills.keys.is_empty() && fills.bar.is_empty());
    }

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
            editor.set_dock(host, DockSlot::Card, Some(id));
            let window = editor.dock_window(host, DockSlot::Card).unwrap();
            let text = editor.regions(window).unwrap().text;
            let mut screen = Screen::default();
            editor.screen_of(window, &mut screen);
            let (mut fills, mut band) = (CardFills::default(), vec![text]);
            fills.fill(&editor, (window, &screen), &mut band);
            assert!(band.is_empty(), "no current line's band");
            assert!(fills.title.is_empty(), "the ground alone");
            assert_eq!(fills.bar, [text]);
            assert_eq!(dock_face(&editor, window), Some(Face::Card));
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
