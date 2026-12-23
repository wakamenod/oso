//! The right group of a header's segments, in their order (ADR 0326, ADR 0314).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::{ServerFace, Status};
use oso_render::{Face, Span};

use super::super::modeline::flutter_face;
use super::super::severity_face;
use super::help::help_key;
use super::update::{self, UpdateShown};
use super::{
    COUNTS_AT, DEFAULT_ENCODING, ENCODING, NOTE, POSITION, PROJECT, REGION, SEGMENT_SPANS,
    SEGMENTS, SERVER, SPACE, Segment, WAITS, again, blank,
};

/// The right group's segments, in their order (ADR 0326), each in its faces and with no blank at
/// either end: the state, the position, then where the window belongs, quiet, its project and space
/// said once when they have one name. A window not selected keeps only its error and warning counts
/// (ADR 0314).
pub(super) fn right_group<'a>(
    status: &'a Status,
    (help, update): (Option<&'a str>, Option<&'a UpdateShown>),
    plain: Face,
) -> [Segment<'a>; SEGMENTS] {
    let none = || Span {
        text: "",
        face: plain,
    };
    let one = |text: &'a str, face, rank| Segment {
        spans: [
            Span {
                text: text.trim(),
                face,
            },
            none(),
            none(),
            none(),
        ],
        rank,
    };
    let [errors, warnings, information] = status.count_parts().map(|(text, severity)| Span {
        text,
        face: severity_face(severity).unwrap_or(plain),
    });
    if !status.selected {
        return std::array::from_fn(|at| match at {
            COUNTS_AT => trimmed([again(&errors), again(&warnings), none(), none()], 0),
            _ => Segment {
                spans: blank(plain),
                rank: 0,
            },
        });
    }
    let split = status.state_split();
    let server = match status.lsp_face {
        ServerFace::Dim => Face::Prompt,
        ServerFace::Plain => plain,
        ServerFace::Warning => Face::Warning,
    };
    let [a, toned, c] = split.note.map(|(text, severity)| Span {
        text,
        face: severity.and_then(severity_face).unwrap_or(plain),
    });
    let encoding = split.encoding.trim();
    let encoding = if encoding == DEFAULT_ENCODING {
        ""
    } else {
        encoding
    };
    let space = if status.space.trim() == status.project.trim() {
        ""
    } else {
        &status.space
    };
    [
        one(&status.lsp, server, SERVER),
        trimmed([errors, warnings, information, none()], 0),
        trimmed([a, toned, c, none()], NOTE),
        one(&status.waits, Face::Prompt, WAITS),
        one(&status.flutter, flutter_face(status), SERVER),
        update::segment(update, plain),
        one(split.before, plain, POSITION),
        one(&status.region, plain, REGION),
        one(&status.project, Face::Prompt, PROJECT),
        one(status.restricted, Face::Prompt, PROJECT),
        one(space, Face::Prompt, SPACE),
        one(encoding, plain, ENCODING),
        one(split.after, plain, 0),
        help_key(help, plain),
    ]
}

/// A segment of `spans`, with no blank before its first text nor after its last.
fn trimmed<'a>(mut spans: [Span<'a>; SEGMENT_SPANS], rank: u8) -> Segment<'a> {
    if let Some(first) = spans.iter_mut().find(|span| !span.text.trim().is_empty()) {
        first.text = first.text.trim_start();
    }
    if let Some(last) = spans
        .iter_mut()
        .rev()
        .find(|span| !span.text.trim().is_empty())
    {
        last.text = last.text.trim_end();
    }
    for span in spans.iter_mut().filter(|span| span.text.trim().is_empty()) {
        span.text = "";
    }
    Segment { spans, rank }
}
