//! The colours of a `.env` file's rows in view (ADR 0385).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - Such a file may hold secrets, so its buffer has no highlights and the syntax threads never see it
//!   (ADR 0111). What is made here is for one frame and one window, goes with the next, and no report,
//!   log or agent is given it.
//! - It costs the lines that the window's rows show, each up to `dotenv::MAX_LINE`.

use oso_core::buffer::Mode;
use oso_core::dotenv::{self, Piece};
use oso_core::editor::Editor;
use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Highlights};
use oso_core::window::{Screen, WindowId};

/// A window's colours of its rows, if it shows a `.env` file.
#[derive(Default)]
pub(super) struct EnvLines(Option<Highlights>);

impl EnvLines {
    /// Fills in what window `id`, as `screen` shows it, has for its text.
    pub(super) fn fill(&mut self, editor: &Editor, (id, screen): (WindowId, &Screen)) {
        self.0 = (editor.window_by_id(id))
            .and_then(|window| editor.buffer(window.buffer()))
            .filter(|buffer| buffer.mode() == Mode::Dotenv && editor.font_lock())
            .map(|buffer| {
                let rows = screen.rows().iter().filter(|row| row.block.is_none());
                coloured(buffer.text(), rows.map(|row| row.start))
            });
    }

    /// These colours, or else `other`.
    pub(super) fn or<'a>(&'a self, other: Option<&'a Highlights>) -> Option<&'a Highlights> {
        self.0.as_ref().or(other)
    }
}

/// `text` with the lines that hold `starts`, ascending, in colour, and the others plain.
fn coloured(text: &Rope, starts: impl Iterator<Item = usize>) -> Highlights {
    let mut faces = Highlights::new(text.len());
    let mut last = None;
    for start in starts {
        let line = text.offset_to_point(start).row;
        if last.replace(line) == Some(line) {
            continue;
        }
        let range = text.line_start(line)..text.line_end(line);
        if range.len() > dotenv::MAX_LINE {
            continue;
        }
        let held = text.slice(range.clone()).to_string();
        let (mut runs, mut at) = (Vec::<(usize, Option<Highlight>)>::new(), 0);
        dotenv::pieces(&held, |piece, what| {
            runs.push((piece.start - at, None));
            runs.push((piece.len(), Some(class(what))));
            at = piece.end;
        });
        if at > 0 {
            runs.retain(|(len, _)| *len > 0);
            faces.replace(range.start..range.start + at, runs);
        }
    }
    faces
}

/// What a piece is drawn as, as in the other files of names and values.
fn class(piece: Piece) -> Highlight {
    match piece {
        Piece::Comment => Highlight::Comment,
        Piece::Export => Highlight::Keyword,
        Piece::Name => Highlight::Property,
        Piece::Value => Highlight::String,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use oso_core::buffer::Buffer;
    use oso_core::frame::FrameSize;

    use super::{Editor, EnvLines, Highlight, Mode, Rope, Screen, coloured};

    /// An editor that shows `path`, which holds `text`, and the colours its window has.
    fn shown(path: &str, text: &str, font_lock: bool) -> (Editor, EnvLines) {
        let mut buffer = Buffer::from_text(path, text);
        buffer.judge_copy(&[PathBuf::from(path)], oso_core::buffer::Verdict::Ordinary);
        buffer.set_mode(Mode::for_path(path.as_ref()));
        let mut editor = Editor::with_buffer(buffer);
        editor.set_frame_size(FrameSize {
            rows: 6,
            columns: 40,
        });
        editor.set_font_lock(font_lock);
        let (mut screen, mut lines) = (Screen::default(), EnvLines::default());
        let id = editor.window().id();
        editor.screen_of(id, &mut screen);
        lines.fill(&editor, (id, &screen));
        (editor, lines)
    }

    #[test]
    fn a_secret_files_rows_have_colours_and_its_buffer_keeps_none() {
        let (editor, lines) = shown("/p/.env", &"A=1\n".repeat(100), true);
        let buffer = editor.current().1;
        assert!(buffer.is_secret() && !buffer.can_highlight());
        assert!(buffer.highlights().is_none());
        let faces = lines.or(buffer.highlights()).unwrap();
        assert_eq!(faces.at(0), Some(Highlight::Property));
        assert_eq!(faces.at(99 * 4), None, "not in view");
    }

    #[test]
    fn with_font_lock_off_or_in_another_mode_there_are_none() {
        assert!(shown("/p/.env", "A=1\n", false).1.or(None).is_none());
        for path in [
            "/p/prod.tfvars",
            "/p/server.pem",
            "/p/.env.toml",
            "/p/a.txt",
        ] {
            assert!(shown(path, "A=1\n", true).1.or(None).is_none(), "{path}");
        }
    }

    #[test]
    fn only_the_lines_asked_for_have_colours() {
        let text = Rope::from("A=1\n# c\nB=2\n");
        let faces = coloured(&text, [4, 8, 10].into_iter());
        assert_eq!(faces.len(), text.len());
        let what = |at| faces.at(at);
        assert_eq!((what(0), what(2)), (None, None), "not in view");
        assert_eq!(what(4), Some(Highlight::Comment));
        assert_eq!(what(7), None, "the line break");
        assert_eq!(what(8), Some(Highlight::Property));
        assert_eq!((what(9), what(10)), (None, Some(Highlight::String)));
    }

    #[test]
    fn a_line_too_long_to_read_is_plain() {
        let text = Rope::from(format!("A={}\nB=2", "x".repeat(20_000)).as_str());
        let faces = coloured(&text, [0, 20_003].into_iter());
        assert_eq!(faces.at(5), None);
        assert_eq!(faces.at(20_003), Some(Highlight::Property));
    }
}
