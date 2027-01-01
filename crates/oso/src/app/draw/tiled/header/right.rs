//! The right group of a header's segments, in their order (ADR 0326, ADR 0314).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::{ServerFace, Status};
use oso_render::{Face, Span};

use super::super::modeline::{debug_face, flutter_face, run_face};
use super::super::severity_face;
use super::help::help_key;
use super::update::{self, UpdateShown};
use super::{
    COUNTS_AT, DEFAULT_ENCODING, ENCODING, NOTE, POSITION, PROJECT, REGION, RUN_AT, SEGMENT_SPANS,
    SEGMENTS, SERVER, SPACE, Segment, UPDATE_AT, WAITS, WAITS_AT, again, blank,
};

/// The right group's segments, in their order (ADR 0326), each in its faces and with no blank at
/// either end: the state, quiet, the position, then where the window belongs, both faint (ADR
/// 0354), its project and space said once when they have one name. A window not selected keeps only its error and warning counts
/// and a device's `still` (ADR 0314).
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
            // It goes whole in a narrow row: a cut word would say nothing.
            WAITS_AT => one(status.still, plain, WAITS),
            _ => Segment {
                spans: blank(plain),
                rank: 0,
            },
        });
    }
    let split = status.state_split();
    let server = match status.lsp_face {
        // One that starts is fainter than one that runs.
        ServerFace::Dim => Face::HeaderFaint,
        ServerFace::Plain => Face::Prompt,
        ServerFace::Warning => Face::Warning,
    };
    let note = if status.device_keys {
        Face::Escape
    } else {
        Face::Prompt
    };
    let [a, toned, c] = split.note.map(|(text, severity)| Span {
        text,
        face: severity.and_then(severity_face).unwrap_or(note),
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
    let server = one(&status.lsp, server, SERVER);
    // A failure never drops: its notice goes by itself, as this keeps it in view (ADR 0361).
    let run = if status.run_failed { 0 } else { SERVER };
    // Nor does a stop, which says where to go (ADR 0371).
    let debug = if status.debug_stopped { 0 } else { SERVER };
    [
        server,
        trimmed([errors, warnings, information, none()], 0),
        trimmed([a, toned, c, none()], NOTE),
        one(&status.waits, Face::Prompt, WAITS),
        one(&status.flutter, flutter_face(status), SERVER),
        // It never drops: a person who does not see it would not know that a save runs code (ADR 0361).
        one(status.on_save, Face::Prompt, 0),
        trimmed(run_parts(status, plain), run),
        one(&status.debug, debug_face(status), debug),
        update::segment(update, Face::Prompt),
        one(split.before, Face::HeaderFaint, POSITION),
        one(&status.region, Face::HeaderFaint, REGION),
        one(&status.project, Face::HeaderFaint, PROJECT),
        one(status.restricted, Face::HeaderFaint, PROJECT),
        one(space, Face::HeaderFaint, SPACE),
        one(encoding, Face::Prompt, ENCODING),
        one(split.after, Face::Prompt, 0),
        help_key(help, plain),
    ]
}

/// How a run does, and apart from it, faint, that it writes nothing: a hint and no error, which a narrow
/// row drops first.
fn run_parts<'a>(status: &'a Status, plain: Face) -> [Span<'a>; SEGMENT_SPANS] {
    let run = status.run.as_str();
    let (time, quiet) = run.split_at(run.find(',').unwrap_or(run.len()));
    let mut parts = blank(plain);
    parts[0] = Span {
        text: time,
        face: run_face(status),
    };
    parts[1] = Span {
        text: quiet,
        face: Face::HeaderFaint,
    };
    parts
}

/// Drops the parts of `segments` that go first: the bar of an update, and that a run writes nothing.
pub(super) fn drop_first(segments: &mut [Segment<'_>; SEGMENTS]) {
    update::drop_bar(&mut segments[UPDATE_AT]);
    segments[RUN_AT].spans[1].text = "";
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

#[cfg(test)]
mod tests;
