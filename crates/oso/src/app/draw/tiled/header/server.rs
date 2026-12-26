//! The letters of `lsp` that light up in turn while a language server starts, in the selected
//! window's header (ADR 0354). The host says which is lit; a header that has dropped the server
//! in a narrow row lights none, and says so, so that nothing wakes for it.
//!
//! Must not depend on: the clock or the servers; it colours what a header laid out.

use oso_render::{Face, Span};

use super::{AT_SEGMENTS, Header, SEGMENT_SPANS, StatusRow};

/// What a server that starts is called.
const NAME: &str = "lsp";

/// What the host and the frame tell each other of a server that starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) struct Start {
    /// The letter that is lit, which the host gives before a frame.
    pub(in crate::app) lit: Option<usize>,
    /// Whether a header of the frame says that a server starts.
    pub(in crate::app) says: bool,
}

/// Lights the letter `lit` where one of `rows` says that a server starts, and returns whether
/// one does. The row keeps its text and its width.
pub(in crate::app::draw) fn light(rows: &mut [StatusRow<'_>], lit: Option<usize>) -> bool {
    let mut says = false;
    for row in rows {
        if let StatusRow::Header(header) = row {
            says |= light_in(header, lit);
        }
    }
    says
}

fn light_in(header: &mut Header<'_>, lit: Option<usize>) -> bool {
    let server = &mut header.spans[AT_SEGMENTS..AT_SEGMENTS + SEGMENT_SPANS];
    if server[0].text != NAME || server[0].face != Face::HeaderFaint {
        return false;
    }
    if lit.is_some() {
        for (at, span) in server.iter_mut().take(NAME.len()).enumerate() {
            *span = Span {
                text: &NAME[at..=at],
                face: if lit == Some(at) {
                    Face::Text
                } else {
                    Face::HeaderFaint
                },
            };
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::editor::{Editor, ServerFace, Status};
    use oso_core::frame::FrameSize;

    use super::super::header;
    use super::*;

    /// A selected window's status with a server in `state`.
    fn status(state: ServerFace) -> Status {
        let mut editor = Editor::with_buffer(Buffer::from_text("main.txt", "text\n"));
        editor.set_frame_size(FrameSize {
            rows: 10,
            columns: 80,
        });
        let mut status = Status::default();
        editor.drawn_status_into(editor.window().id(), &mut status);
        (status.lsp, status.lsp_face) = (NAME.to_owned(), state);
        status
    }

    /// Whether the header of `status` says that a server starts, its text, and the letters in
    /// the text's colour that are the server's.
    fn drawn(status: &Status, columns: usize, lit: Option<usize>) -> (bool, String, String) {
        let mut rows = [StatusRow::Header(header(
            status,
            (None, false, None),
            (columns, None, None),
        ))];
        let says = light(&mut rows, lit);
        let spans = rows[0].spans();
        let server = &spans[AT_SEGMENTS..AT_SEGMENTS + SEGMENT_SPANS];
        let bright = server.iter().filter(|span| span.face == Face::Text);
        (
            says,
            spans.iter().map(|span| span.text).collect(),
            bright.map(|span| span.text).collect(),
        )
    }

    #[test]
    fn one_letter_is_lit_and_the_text_stays_as_it_was() {
        let starts = status(ServerFace::Dim);
        let (says, still, bright) = drawn(&starts, 80, None);
        assert!(says && still.ends_with("  lsp  1:0 "), "{still:?}");
        assert_eq!(bright, "", "all faint");
        for (at, letter) in ["l", "s", "p"].into_iter().enumerate() {
            let expected = (true, still.clone(), letter.to_owned());
            assert_eq!(drawn(&starts, 80, Some(at)), expected);
        }
    }

    #[test]
    fn a_server_that_runs_or_that_a_narrow_row_dropped_lights_nothing() {
        for state in [ServerFace::Plain, ServerFace::Warning] {
            let (says, _, bright) = drawn(&status(state), 80, Some(0));
            assert_eq!((says, &bright[..]), (false, ""), "{state:?}");
        }
        let (says, narrow, _) = drawn(&status(ServerFace::Dim), 14, Some(0));
        assert!(!says && !narrow.contains(NAME), "{narrow:?}");
        // One not selected says nothing of its server (ADR 0314).
        let mut other = status(ServerFace::Dim);
        other.selected = false;
        assert!(!drawn(&other, 80, Some(0)).0);
    }
}
