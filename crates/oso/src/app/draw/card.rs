//! What a native session's card and a request's line draw behind their text (ADR 0180, ADR 0182):
//! the band behind a card's title row, each row of a line, or a question's choices' title rows, a
//! chip behind each key of oso's, and the completion's colour behind the option a question's mark is
//! on. A band, a chip and the mark are where the highlights say oso's words, keys and mark are,
//! which only `sessions::native::card` and `sessions::native::request` give, and only to oso's own
//! words: what Claude's text holds is never looked at.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::rope::Rope;
use oso_core::syntax::Highlight;
use oso_core::syntax::Highlights;
use oso_core::window::{DockSlot, Screen, WindowId};
use oso_render::Face;

use super::chip::chip;
use crate::sessions::native::render::Face as Kind;
use crate::sessions::native::request::choices::MARK;

/// The face docked window `id` is drawn over, if it is one: a card's or a line's own, and the
/// float's for the others (ADR 0170), a question's choices among them, which stand in the line's
/// place while its answer input has the composer's (ADR 0182).
pub(super) fn dock_face(editor: &Editor, id: WindowId) -> Option<Face> {
    let (host, slot) = editor.window_by_id(id)?.docked()?;
    match slot {
        DockSlot::Card if answering(editor, host) => Some(Face::Float),
        DockSlot::Card => Some(Face::Card),
        DockSlot::Strip | DockSlot::Composer => Some(Face::Float),
    }
}

/// Whether what is docked under `host` is a question's answer input in the composer's place.
fn answering(editor: &Editor, host: BufferId) -> bool {
    let composer = editor.dock_window(host, DockSlot::Composer);
    let shown = composer.and_then(|id| editor.window_by_id(id));
    shown
        .and_then(|window| editor.buffer(window.buffer()))
        .is_some_and(|buffer| buffer.mode() == Mode::Answer)
}

/// What a card fills behind its text, kept from frame to frame.
#[derive(Default)]
pub(super) struct CardFills {
    pub(super) title: Vec<CellRect>,
    pub(super) keys: Vec<CellRect>,
    /// The row of the option a question's mark is on.
    pub(super) marked: Vec<CellRect>,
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
        self.keys.clear();
        self.marked.clear();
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
                // Highlighting off: a card's title row, and every row of a line, have their band.
                if line == 0 || buffer.mode() == Mode::Request {
                    self.title.push(on_row);
                }
                continue;
            };
            let (start, end) = (buffer.text().line_start(line), buffer.text().line_end(line));
            match buffer.mode() {
                Mode::Request => match lead(buffer.text(), highlights, start..end) {
                    Lead::Title => self.title.push(on_row),
                    Lead::Marked => self.marked.push(on_row),
                    Lead::Option => {}
                },
                _ if line == 0 => self.title.push(on_row),
                _ => {}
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

/// What a row of a line's buffer starts with, as its highlights say.
enum Lead {
    /// oso's words on the band: a line's row, or the choices' title's.
    Title,
    /// An option's row, the mark on it.
    Marked,
    /// Another option's row.
    Option,
}

/// What the row at `bytes` of a line's buffer, `text`, starts with: its first byte in the band's
/// highlight is oso's words; else its first highlighted run is the option's lead, oso's, which says
/// whether the mark is on it.
fn lead(text: &Rope, highlights: &Highlights, bytes: std::ops::Range<usize>) -> Lead {
    let mut runs = highlights.runs(bytes);
    let Some((first, highlight)) = runs.next() else {
        return Lead::Title;
    };
    if highlight == Some(Highlight::CardTitle) || first.is_empty() {
        return Lead::Title;
    }
    let lead = std::iter::once((first, highlight))
        .chain(runs)
        .find(|(_, highlight)| highlight.is_some());
    match lead {
        Some((range, Some(highlight)))
            if highlight == Kind::Prompt.highlight() && starts_with(text, range.start, MARK) =>
        {
            Lead::Marked
        }
        _ => Lead::Option,
    }
}

/// Whether `text` holds `piece` at `at`, read in place.
fn starts_with(text: &Rope, at: usize, piece: &str) -> bool {
    let end = at + piece.len();
    if end > text.len() {
        return false;
    }
    let mut want = piece.as_bytes();
    for chunk in text.chunks_in_range(at..end) {
        let Some(rest) = want.strip_prefix(chunk.as_bytes()) else {
            return false;
        };
        want = rest;
    }
    want.is_empty()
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
        assert!(fills.title.is_empty() && fills.keys.is_empty());
    }

    #[test]
    fn a_requests_line_is_a_band_on_every_row_with_a_chip_on_each_lit_key() {
        use crate::sessions::native::request::line::{Says, line};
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
        let mut fill = |answers| {
            let says = Says {
                here: true,
                answers,
            };
            let line = line(&request.block, &request.reading, says, 40);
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
            assert!(fills.title.iter().all(|row| row.columns == text.columns));
            assert_eq!(dock_face(&editor, window), Some(Face::Card));
            (line.rows, fills.title.len(), fills.keys.len())
        };
        let (rows, bands, keys) = fill(true);
        assert!(rows > 1 && bands == rows, "{bands} of {rows}");
        assert!(keys >= 3, "{keys}");
        // Dim, no key has a chip.
        assert_eq!(fill(false), (rows, rows, 0));
    }

    /// A question's choices: the band behind their title's rows alone, the completion's colour behind
    /// the row of the option the mark is on, wherever Claude's text says `›`, and the float's face
    /// behind the rest (ADR 0182, the author's (a) on Q7).
    #[test]
    fn the_choices_title_has_the_band_and_the_marked_option_the_completions_colour() {
        use crate::sessions::native::request::choices::{Says, choices};
        use crate::sessions::native::request::questions::Questions;
        use crate::sessions::native::wire::card::Asked;
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 30,
            columns: 80,
        });
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let asked = Asked {
            question: "Which?".into(),
            header: String::new(),
            // Claude's labels say what oso's mark says.
            options: vec![
                ("› not the mark".into(), String::new()),
                ("Two".into(), String::new()),
                ("Three".into(), String::new()),
            ],
            multi: false,
        };
        let mut questions = Questions::new(vec![asked]);
        questions.move_mark(1);
        let says = Says {
            answers: true,
            text: false,
        };
        let shown = choices(&questions, says, 0, 80, 10);
        let line = editor.add_internal_buffer("*request: s*", Mode::Request);
        editor.set_internal_text(line, &shown.shown.text);
        let mut highlights = Highlights::new(shown.shown.text.len());
        let mut at = 0;
        for (len, face) in shown.shown.runs() {
            highlights.replace(at..at + len, [(len, face)]);
            at += len;
        }
        let _ = editor.set_internal_highlights(line, highlights);
        editor.set_dock(host, DockSlot::Card, Some(line));
        let answer = editor.add_internal_buffer("*answer: s*", Mode::Answer);
        editor.set_dock(host, DockSlot::Composer, Some(answer));
        let window = editor.dock_window(host, DockSlot::Card).unwrap();
        assert_eq!(
            dock_face(&editor, window),
            Some(Face::Float),
            "the float's face"
        );
        let text = editor.regions(window).unwrap().text;
        let mut screen = Screen::default();
        editor.screen_of(window, &mut screen);
        let mut fills = CardFills::default();
        fills.fill(&editor, (window, &screen), &mut Vec::new());
        let title = shown.rows - shown.shows;
        let rows = |cells: &[CellRect]| cells.iter().map(|r| r.row - text.row).collect::<Vec<_>>();
        assert_eq!(
            rows(&fills.title),
            (0..title).collect::<Vec<_>>(),
            "the title's rows"
        );
        assert_eq!(
            rows(&fills.marked),
            [shown.marked.unwrap()],
            "the marked option's row"
        );
        assert_eq!(shown.marked, Some(title + 1));
        // Without the answer input, the line's own face.
        editor.set_dock(host, DockSlot::Composer, None);
        assert_eq!(dock_face(&editor, window), Some(Face::Card));
    }
}
