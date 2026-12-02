//! What `RET` opens in a reply of a native session (ADR 0198): the web address or the path
//! written at a column of one of its drawn lines, or the target of the link whose words are
//! there.
//!
//! Must not depend on: files, threads or the editor; what a path names is the host's to find.
//!
//! - Only a reply's lines are looked at, the one point is on when the key comes, read by
//!   `marks` as the mark it is drawn with is (ADR 0207): a byte is marked exactly where `RET`
//!   opens something, but in a link's words, which keep their own look and open their target.
//! - A link's words give its target, the one `shown` read for them on their line: a hidden
//!   target ([`Found::Target`]), unless the words show it whole.
//! - Lines past [`MAX_LINE`] bytes are not read; finding which piece point is on walks the
//!   whole reply once per key, as drawing it whole does: at most `wire`'s 1 MiB.

use std::ops::Range;

pub use super::marks::MAX_LINE;
use super::marks::{Opens, is_path, piece_opens, spans, suffix};
use super::render::reply_lines;
use super::rows::{Kind, Row};
use super::shown::{self, LineStart, Style};

/// What `RET` found to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// A web address, as written.
    Address(String),
    /// A web address a link's words lead to, which does not show as they do: a hidden target.
    Target(String),
    /// A path, as written, and the line and column written after it, from 1.
    Path {
        path: String,
        line: Option<usize>,
        column: Option<usize>,
    },
}

/// What opens at byte `column` of line `line` of reply `row`, counting its gap's blank line,
/// whose text in the buffer is `drawn`, drawn for a window `width` cells wide. `None` for a row
/// that is no reply, or nothing there. Should `drawn` not be the line the reply draws there,
/// only `drawn` is read.
pub fn in_reply(row: &Row, line: usize, drawn: &str, column: usize, width: usize) -> Option<Found> {
    let Kind::Reply {
        text,
        streaming,
        cut,
    } = &row.kind
    else {
        return None;
    };
    if drawn.len() > MAX_LINE {
        return None;
    }
    let Some(walked) = walk_to(row, text, line, *streaming && !*cut, width) else {
        return in_line(drawn, column);
    };
    if walked.text != drawn {
        return in_line(drawn, column);
    }
    // A line of a fence's code opens nothing, as `marks` marks nothing there.
    if walked.pieces.iter().any(|piece| piece.code) {
        return None;
    }
    let piece = walked.pieces.iter().find(|p| p.range.contains(&column));
    match piece {
        Some(Placed {
            style: Some(Style::Link),
            from: Some(from),
            range,
            ..
        }) => match target(text, *from) {
            // Words that show their target whole hide nothing.
            Some(Found::Target(address))
                if walked.text.get(range.clone()) == Some(address.as_str()) =>
            {
                Some(Found::Address(address))
            }
            Some(found) => Some(found),
            None => in_line(drawn, column),
        },
        Some(piece) => span_at(drawn, column)
            .filter(|(_, opens)| piece_opens(piece.style, piece.code, *opens))
            .map(|(range, opens)| written(drawn, range, opens)),
        None => in_line(drawn, column),
    }
}

/// A piece of a drawn line: where in the line it is, its style, where in the text it is from,
/// and whether it is a fence's code.
struct Placed {
    range: Range<usize>,
    style: Option<Style>,
    from: Option<usize>,
    code: bool,
}

/// A line as the reply draws it.
struct Walked {
    text: String,
    pieces: Vec<Placed>,
}

/// Line `line` of reply `row`, its gap's blank line counted, drawn from `text`.
fn walk_to(row: &Row, text: &str, line: usize, streams: bool, width: usize) -> Option<Walked> {
    let mut number = usize::from(row.gap);
    let mut found = None;
    reply_lines(
        row,
        text,
        LineStart::default(),
        streams,
        width,
        |mark, pieces, _| {
            if number == line {
                let mut walked = Walked {
                    text: mark.to_owned(),
                    pieces: Vec::with_capacity(pieces.len()),
                };
                for piece in pieces {
                    let start = walked.text.len();
                    walked.text.push_str(piece.text);
                    walked.pieces.push(Placed {
                        range: start..walked.text.len(),
                        style: piece.style,
                        from: piece.from,
                        code: piece.code.is_some(),
                    });
                }
                found = Some(walked);
            }
            number += 1;
        },
    );
    found
}

/// The target of the link whose words are at byte `from` of `text`, exactly as `shown` read
/// it on their line, as an address or a path.
fn target(text: &str, from: usize) -> Option<Found> {
    let from = text.floor_char_boundary(from);
    let start = text[..from].rfind('\n').map_or(0, |at| at + 1);
    let end = text[from..].find('\n').map_or(text.len(), |at| from + at);
    if end - start > MAX_LINE {
        return None;
    }
    let written = shown::link_target(&text[start..end], from - start)?;
    if written.starts_with("https://") || written.starts_with("http://") {
        return Some(Found::Target(written.to_owned()));
    }
    let (path, line, column) = suffixed(written);
    is_path(path).then(|| Found::Path {
        path: path.to_owned(),
        line,
        column,
    })
}

/// What opens at byte `column` of `line`, a drawn line.
pub fn in_line(line: &str, column: usize) -> Option<Found> {
    if line.len() > MAX_LINE || column >= line.len() {
        return None;
    }
    span_at(line, column).map(|(range, opens)| written(line, range, opens))
}

/// The span of `line` that holds byte `column`, and what it opens.
fn span_at(line: &str, column: usize) -> Option<(Range<usize>, Opens)> {
    let mut found = None;
    spans(line, |range, opens| {
        if found.is_none() && range.contains(&column) {
            found = Some((range, opens));
        }
    });
    found
}

/// What `opens`, the span `range` of `line`, names, as written.
fn written(line: &str, range: Range<usize>, opens: Opens) -> Found {
    match opens {
        Opens::Address => Found::Address(line[range].to_owned()),
        Opens::Path {
            end,
            line: at,
            column,
        } => Found::Path {
            path: line[range.start..end].to_owned(),
            line: at,
            column,
        },
    }
}

/// `written`, a link's target, as its path and the line and column after it.
fn suffixed(written: &str) -> (&str, Option<usize>, Option<usize>) {
    let at = written.find([':', '#']).unwrap_or(written.len());
    let (line, column, taken) = suffix(&written[at..]);
    if at + taken == written.len() {
        (&written[..at], line, column)
    } else {
        (written, None, None)
    }
}

#[cfg(test)]
mod tests;
