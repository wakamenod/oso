//! A thought's row (ADR 0165, "The rows' look, as built"; ADR 0200): its name and time in the tool
//! rows' columns (ADR 0327), and, folded, its first line after them, in a thought's face, cut to
//! the window.
//!
//! Must not depend on: the theme, the UI or files; plain functions over a thought's text.
//!
//! - Only the first [`LOOKED_AT`] bytes of a thought are read for its first line, so a row costs
//!   the same whatever the thought holds.
//! - The first line is the first that has words. Markdown's marks at its start (`#`, `- `, `* `,
//!   `+ `, `> `) and a `**…**` around all of it are left out; marks inside it stay as written.
//! - Its control and reordering characters are escaped, as in a message from another session.
//! - While the thought streams, its first line shows once it has ended, so that it is drawn once,
//!   not once a part.

use oso_core::editor::row_text;

use super::columns::Columns;
use super::{Face, Rendered};
use crate::sessions::native::doing::took;

/// The most bytes of a thought read for its first line.
const LOOKED_AT: usize = 1024;

/// What stands between a thought's mark and its name: as wide as a tool's badge and the space
/// after it, so that the name stands where a tool's does.
const NO_BADGE: &str = "  ";

/// The first line of `text` that has words, without the Markdown marks it starts with; `None` if
/// none has, or, while the thought is `streaming`, until that line has ended.
pub(in crate::sessions::native) fn first_line(text: &str, streaming: bool) -> Option<&str> {
    let mut end = text.len().min(LOOKED_AT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    // A line longer than what is read is cut there anyway.
    let read_all = end == text.len();
    let mut rest = &text[..end];
    loop {
        let (line, after) = match rest.split_once('\n') {
            Some((line, after)) => (line, Some(after)),
            None => (rest, None),
        };
        let words = line.trim();
        if !words.is_empty() {
            let ended = after.is_some() || !read_all || !streaming;
            return Some(unmarked(words)).filter(|words| ended && !words.is_empty());
        }
        rest = after?;
    }
}

/// `line` without the marks a Markdown heading, item or quote starts with, and without a `**…**`
/// around all of it.
fn unmarked(line: &str) -> &str {
    let hashes = line.trim_start_matches('#');
    let line = match hashes.len() < line.len() && hashes.starts_with(' ') {
        true => hashes.trim_start(),
        false => line,
    };
    let line = (["- ", "* ", "+ ", "> "].iter())
        .find_map(|mark| line.strip_prefix(mark))
        .map_or(line, str::trim_start);
    let strong = (line.strip_prefix("**")).and_then(|inner| inner.strip_suffix("**"));
    strong
        .filter(|inner| !inner.is_empty() && !inner.contains("**"))
        .unwrap_or(line)
}

/// A thought's row at the end of `out`, after `indent`, for a window `width` cells wide or of no
/// width yet: its mark, `Thinking` and its time in the tool rows' columns, then, folded, its
/// first line; open, its text under it. With no text, nothing opens: `·`, as a call with nothing
/// to show, so that the reply after it does not read as its folded lines.
pub(super) fn thought_row(
    out: &mut Rendered,
    (text, millis, streaming): (&str, Option<u64>, bool),
    folded: bool,
    indent: &str,
    width: usize,
) {
    let (mark, face) = match (streaming, text.is_empty(), folded) {
        (true, ..) => ("…", Face::Running),
        (false, true, _) => ("·", Face::Dim),
        (false, false, true) => ("▸", Face::Dim),
        (false, false, false) => ("▾", Face::Dim),
    };
    let start = out.text.len();
    out.put(indent, Some(Face::Dim));
    out.put(mark, Some(face));
    out.put(&format!(" {NO_BADGE}"), None);
    let first = (first_line(text, streaming)).filter(|_| folded);
    let columns = Columns {
        name: "Thinking".to_owned(),
        result: (millis.filter(|_| !streaming)).map(|millis| (took(millis), Some(Face::Dim))),
        target: first.map(row_text).unwrap_or_default(),
        cut: true,
        faces: Some((Face::Dim, Face::Thought)),
        ..Columns::default()
    };
    let before = oso_core::minibuffer::cells_of(&out.text[start..]);
    columns.put(out, before, width);
    out.put("\n", None);
    if !folded && !text.is_empty() {
        out.lines(
            text,
            &format!("{indent}    "),
            Some(Face::Dim),
            Some(Face::Thought),
        );
    }
}

#[cfg(test)]
mod tests;
