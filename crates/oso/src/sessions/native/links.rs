//! What `RET` opens in a reply of a native session (ADR 0198): the web address or the path
//! written at a column of one of its drawn lines, or the target of the link whose words are
//! there.
//!
//! Must not depend on: files, threads or the editor; what a path names is the host's to find.
//!
//! - Only a reply's lines are looked at, and only the one point is on, when the key comes:
//!   drawing a reply costs what it did. A fence's code holds no link; inline code holds paths
//!   but no address, which it shows rather than offers.
//! - An address is `https://` or `http://`, after no letter or digit, and a letter or digit, up
//!   to a space, a control character, a quote, a backtick, `<`, `>`, `、`, `。`, `「`, `」`, `（`
//!   or `）`, less any of `. , ; : ! ? ] *` at its end and a `)` there while it holds no `(`.
//! - A path is a run of ASCII letters, digits and `_ . ~ / @ + -` that ends in a name of at
//!   least four bytes with an extension, starts with `/`, `~/`, `./` or `../`, or has two slashes; not one with `//`, a
//!   mail address, nor what follows a `:`. `:L`, `:L:C`, `#LL` and `#LL-LM` after it give the
//!   line and the column.
//! - A link's words give its target, the one `shown` read for them on their line.
//! - O(line), and lines past [`MAX_LINE`] bytes are not read; finding which piece point is on
//!   walks the whole reply once per key, as drawing it whole does: at most `wire`'s 1 MiB.

use std::ops::Range;

use super::render::reply_lines;
use super::rows::{Kind, Row};
use super::shown::{self, LineStart, Style};

/// The longest line read, in bytes, as `shown`'s marks.
pub const MAX_LINE: usize = 16 << 10;

/// What `RET` found to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// A web address, as written.
    Address(String),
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
    let piece = walked.pieces.iter().find(|p| p.range.contains(&column));
    match piece {
        // A fence's code is code, whatever it names.
        Some(piece) if piece.code => None,
        Some(Placed {
            style: Some(Style::Link),
            from: Some(from),
            ..
        }) => target(text, *from).or_else(|| in_line(drawn, column)),
        Some(Placed {
            style: Some(Style::Code | Style::StrongCode),
            ..
        }) => in_line(drawn, column).filter(|found| matches!(found, Found::Path { .. })),
        _ => in_line(drawn, column),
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
        return Some(Found::Address(written.to_owned()));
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
    let addresses = addresses(line);
    if let Some(range) = addresses.iter().find(|range| range.contains(&column)) {
        return Some(Found::Address(line[range.clone()].to_owned()));
    }
    let bytes = line.as_bytes();
    let mut at = 0;
    while at <= column && at < bytes.len() {
        if !path_byte(bytes[at]) {
            at += 1;
            continue;
        }
        let start = at;
        let end = bytes[start..]
            .iter()
            .position(|b| !path_byte(*b))
            .map_or(bytes.len(), |run| start + run);
        at = end;
        if addresses
            .iter()
            .any(|range| range.start < end && start < range.end)
        {
            continue;
        }
        // The full stop that ends a sentence is not the file's.
        let mut token_end = end;
        while token_end > start && bytes[token_end - 1] == b'.' {
            token_end -= 1;
        }
        let token = &line[start..token_end];
        // After a colon is a scheme's rest or a line's number.
        if start > 0 && bytes[start - 1] == b':' || !is_path(token) {
            continue;
        }
        let (line_number, column_number, taken) = suffix(&line[token_end..]);
        if (start..token_end + taken).contains(&column) {
            return Some(Found::Path {
                path: token.to_owned(),
                line: line_number,
                column: column_number,
            });
        }
    }
    None
}

/// Each web address of `line`, as [`in_line`] reads it.
fn addresses(line: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(index) = line[at..].find("http") {
        let start = at + index;
        at = start + 4;
        let rest = &line[start..];
        let scheme = if rest.starts_with("https://") {
            8
        } else if rest.starts_with("http://") {
            7
        } else {
            continue;
        };
        let before = line[..start].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric()) {
            continue;
        }
        if !rest[scheme..]
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        {
            continue;
        }
        let len = rest
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace()
                    || c.is_control()
                    || matches!(
                        c,
                        '"' | '\'' | '`' | '<' | '>' | '、' | '。' | '「' | '」' | '（' | '）'
                    )
            })
            .map_or(rest.len(), |(index, _)| index);
        let end = start + trimmed(&rest[..len]);
        found.push(start..end);
        at = end.max(at);
    }
    found
}

/// How much of `address` is the address: less the stops that end a sentence after it, and a
/// `)` with no `(` in it.
fn trimmed(address: &str) -> usize {
    let paired = address.contains('(');
    let mut end = address.len();
    while let Some(&last) = address.as_bytes()[..end].last() {
        let stop = matches!(last, b'.' | b',' | b';' | b':' | b'!' | b'?' | b']' | b'*')
            || last == b')' && !paired;
        if !stop {
            break;
        }
        end -= 1;
    }
    end
}

/// Whether `b` may be in a path [`in_line`] reads.
fn path_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"_.~/@+-".contains(&b)
}

/// The line and column written at the start of `rest`, and how many bytes they take: `:L`,
/// `:L:C`, `#LL` or `#LL-LM`, `#LL-M`.
fn suffix(rest: &str) -> (Option<usize>, Option<usize>, usize) {
    let number = |text: &str| {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let value = text[..digits].parse::<usize>().ok().filter(|n| *n > 0);
        value.map(|value| (value, digits))
    };
    if let Some(after) = rest.strip_prefix(':') {
        let Some((line, digits)) = number(after) else {
            return (None, None, 0);
        };
        let taken = 1 + digits;
        if let Some((column, more)) = after[digits..].strip_prefix(':').and_then(number) {
            return (Some(line), Some(column), taken + 1 + more);
        }
        return (Some(line), None, taken);
    }
    if let Some(after) = rest.strip_prefix("#L") {
        let Some((line, digits)) = number(after) else {
            return (None, None, 0);
        };
        let mut taken = 2 + digits;
        if let Some(range) = after[digits..].strip_prefix('-') {
            let range = range.strip_prefix('L').map_or((range, 1), |r| (r, 2));
            if let Some((_, more)) = number(range.0) {
                taken += range.1 + more;
            }
        }
        return (Some(line), None, taken);
    }
    (None, None, 0)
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

/// Whether `token`, a run of path bytes, is shaped like a path: prose is left alone, so
/// `and/or`, `e.g`, `v1.2` and a mail address are not.
fn is_path(token: &str) -> bool {
    if token.is_empty()
        || !token.bytes().all(path_byte)
        || !token.bytes().any(|b| b.is_ascii_alphabetic())
        || token.contains("//")
    {
        return false;
    }
    let slashes = token.bytes().filter(|b| *b == b'/').count();
    if token.contains('@') && slashes == 0 {
        return false;
    }
    let name = token.rsplit('/').next().unwrap_or(token);
    let rooted = ["/", "~/", "./", "../"]
        .iter()
        .any(|p| token.starts_with(p));
    rooted || slashes >= 2 || named(name)
}

/// Whether `name` is at least four bytes and ends in an extension: a letter or digit, `_` or
/// `-`, a `.`, a letter and at most nine letters or digits.
fn named(name: &str) -> bool {
    let Some(dot) = name.rfind('.') else {
        return false;
    };
    let extension = &name[dot + 1..];
    let before = dot
        .checked_sub(1)
        .map(|at| name.as_bytes()[at])
        .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    name.len() >= 4
        && before
        && extension
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic())
        && extension.len() <= 10
        && extension.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests;
