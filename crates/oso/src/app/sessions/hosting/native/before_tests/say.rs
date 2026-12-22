//! What the harness writes of a drawn thing: its lines, each with where its faces lie.
//!
//! Must not depend on: the stream's events, or how any type of theirs prints itself: these words
//! stay the same while those change (ADR 0341, step 2).

use std::borrow::Cow;
use std::fmt::Write as _;
use std::ops::Range;

use oso_core::buffer::Buffer;
use oso_core::syntax::Highlight;

use crate::sessions::native::render::{Face, Rendered};

/// The longest line said whole, in bytes.
const MAX_SAID: usize = 1024;

/// A stretch of text and the highlight it is drawn in.
type Run = (Range<usize>, Highlight);

/// `runs`, those of one highlight that touch as one: they are drawn as one.
fn joined(runs: impl IntoIterator<Item = Run>) -> Vec<Run> {
    let mut joined: Vec<Run> = Vec::new();
    for (range, highlight) in runs {
        match joined.last_mut() {
            Some((last, same)) if *same == highlight && last.end == range.start => {
                last.end = range.end;
            }
            _ => joined.push((range, highlight)),
        }
    }
    joined
}

/// `line`, or, when it is longer than [`MAX_SAID`], its ends and how many bytes it has.
fn ends(line: &str) -> Cow<'_, str> {
    if line.len() <= MAX_SAID {
        return line.into();
    }
    let head = &line[..line.floor_char_boundary(32)];
    let tail = &line[line.ceil_char_boundary(line.len() - 32)..];
    format!("{head}⟨{} bytes⟩{tail}", line.len()).into()
}

/// `text`, a line each after `| `, and under it the columns in bytes of each of `runs` on it. A
/// line that ends in a space ends in `¶`, and one with no line break in `¬`; `"` says a line's
/// runs are at the columns of the line's before it.
fn lines(text: &str, runs: &[Run]) -> String {
    let mut out = String::new();
    let mut at = 0;
    let mut last = String::new();
    for line in text.split_inclusive('\n') {
        let (start, end) = (at, at + line.len());
        at = end;
        let shown = line.strip_suffix('\n').unwrap_or(line);
        out.push_str(if shown.is_empty() { "  |" } else { "  | " });
        out.push_str(&ends(shown));
        if shown.ends_with(' ') {
            out.push('¶');
        }
        if shown.len() == line.len() {
            out.push('¬');
        }
        out.push('\n');
        let mut faces = String::new();
        for (range, highlight) in runs {
            let (from, to) = (range.start.max(start), range.end.min(end));
            if from < to {
                let before = if faces.is_empty() { "" } else { ", " };
                let (from, to) = (from - start, to - start);
                let _ = write!(faces, "{before}{from}-{to} {highlight:?}");
            }
        }
        if !faces.is_empty() {
            let shown = if faces == last { "\"" } else { &faces };
            let _ = writeln!(out, "  ^ {shown}");
        }
        last = faces;
    }
    out
}

/// `text` with `faces` over it.
pub(super) fn faced(text: &str, faces: &[(Range<usize>, Face)]) -> String {
    let faces = faces.iter();
    lines(
        text,
        &joined(faces.map(|(range, face)| (range.clone(), face.highlight()))),
    )
}

/// All a rendered row says: its lines and faces, then the places of its calls, its pictures'
/// lines and its tables, and whether a width cut it.
pub(super) fn rendered(rendered: &Rendered) -> String {
    let mut out = faced(&rendered.text, &rendered.faces);
    for (slot, range) in &rendered.calls {
        let _ = writeln!(out, "  call {slot} at {range:?}");
    }
    for (range, line) in &rendered.pictures {
        let _ = writeln!(out, "  picture {line:?} at {range:?}");
    }
    for range in &rendered.tables {
        let _ = writeln!(out, "  table at {range:?}");
    }
    if rendered.fitted {
        out.push_str("  fitted\n");
    }
    out
}

/// `buffer` as a window would draw it.
pub(super) fn buffer(buffer: &Buffer) -> String {
    let text = buffer.text().to_string();
    let runs = (buffer.highlights().into_iter())
        .flat_map(|highlights| highlights.runs(0..text.len()))
        .filter_map(|(range, highlight)| Some((range, highlight?)));
    lines(&text, &joined(runs))
}
