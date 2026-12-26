//! What opens in a line of a native session's reply, by its shape alone (ADR 0198, ADR 0207):
//! its web addresses and paths, and what each piece of a drawn line opens. The mark a reply's
//! line is drawn with and what `RET` opens read it here, so that they never differ.
//!
//! Must not depend on: `render`, `links`, files or the editor; this is a leaf both use.
//!
//! - An address is `https://` or `http://`, after no letter or digit, and a letter or digit, up
//!   to a space, a control character, a quote, a backtick, `<`, `>`, `、`, `。`, `「`, `」`, `（`
//!   or `）`, less any of `. , ; : ! ? ] *` at its end and a `)` there while it holds no `(`.
//! - A path is a run of ASCII letters, digits and `_ . ~ / @ + -` that ends in a name of at
//!   least four bytes with an extension, starts with `/`, `~/`, `./` or `../`, or has two
//!   slashes; not one with `//`, a mail address, nor what follows a `:`. `:L`, `:L:C`, `#LL` and
//!   `#LL-LM` after it give the line and the column.
//! - A line of a fence's code opens nothing; inline code opens paths but no address, which it shows
//!   rather than offers; a link's words, and a target that shows, keep their own look.
//! - A path is marked as a link's words are, underlined; an address as a target that shows,
//!   with no line under it (ADR 0165).
//! - O(line), with no copy: only a word with a `.` or a `/` is asked whether it is a path, a
//!   line past [`MAX_LINE`] bytes is not read, and past [`MAX_SPANS`] in a line none is.

use std::ops::Range;

use super::shown::{Piece, Style};

/// The longest line read, in bytes, as `shown`'s marks.
pub const MAX_LINE: usize = 16 << 10;

/// The most addresses and paths read in a line: past them, the rest of it is prose. A row
/// draws at most 8 lines under its text anyway (ADR 0165).
pub const MAX_SPANS: usize = 64;

/// What marks a reply's drawn lines, with room kept from line to line.
#[derive(Debug, Default)]
pub struct Marker {
    spans: Vec<(Range<usize>, Opens)>,
    marks: Vec<(Range<usize>, Style)>,
    /// Only addresses are marked.
    addresses: bool,
}

impl Marker {
    /// One that marks no path: for a text no path opens in, as a server's description, where
    /// `java.base` is no file (ADR 0138).
    pub fn addresses() -> Self {
        Self {
            addresses: true,
            ..Self::default()
        }
    }

    /// The stretches of `line`, a reply's drawn line whose `pieces` follow its first `mark`
    /// bytes, that are marked, in order, each within a piece, and the style each is marked in:
    /// a path a link's words', an address a target's.
    pub fn line(
        &mut self,
        line: &str,
        mark: usize,
        pieces: &[Piece<'_>],
    ) -> &[(Range<usize>, Style)] {
        self.marks.clear();
        // A line of a fence's code opens nothing, whatever else it holds: a quote's or a
        // list's marks.
        if pieces.iter().any(|piece| piece.code.is_some()) {
            return &self.marks;
        }
        self.spans.clear();
        spans(line, |range, opens| {
            if !self.addresses || opens == Opens::Address {
                self.spans.push((range, opens));
            }
        });
        let mut spans = self.spans.iter().peekable();
        let mut at = mark;
        for piece in pieces {
            let (start, end) = (at, at + piece.text.len());
            at = end;
            let kept = matches!(piece.style, Some(Style::Link | Style::Target));
            while let Some((range, opens)) = spans.peek() {
                if range.start >= end {
                    break;
                }
                let (left, right) = (range.start.max(start), range.end.min(end));
                if !kept && left < right && piece_opens(piece.style, piece.code.is_some(), *opens) {
                    let style = match opens {
                        Opens::Address => Style::Target,
                        Opens::Path { .. } => Style::Link,
                    };
                    self.marks.push((left..right, style));
                }
                if range.end > end {
                    break;
                }
                spans.next();
            }
        }
        &self.marks
    }
}

/// What a span of a drawn line opens, as [`spans`] reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// A web address: the whole span.
    Address,
    /// A path, which ends at byte `end` of the line, and the line and column written after it.
    Path {
        end: usize,
        line: Option<usize>,
        column: Option<usize>,
    },
}

/// Whether a piece of a reply's line in `style`, a fence's code if `code`, opens `opens`
/// where a span of it is: a fence's code opens nothing, whatever it names, and inline code
/// paths but no address, which it shows rather than offers. The mark drawn and `RET` both ask.
pub fn piece_opens(style: Option<Style>, code: bool, opens: Opens) -> bool {
    !code
        && (!matches!(style, Some(Style::Code | Style::StrongCode))
            || matches!(opens, Opens::Path { .. }))
}

/// Gives `each` every address and path of `line`, in order, none over another: an address, or
/// a path with the line and column after it, the first [`MAX_SPANS`] of them. Nothing of a
/// line past [`MAX_LINE`], nor of one with no `.` or `/`, which both need. O(line).
pub fn spans(line: &str, each: impl FnMut(Range<usize>, Opens)) {
    if line.len() > MAX_LINE || !line.bytes().any(|b| b == b'.' || b == b'/') {
        return;
    }
    let mut each = each;
    let mut left = MAX_SPANS;
    // Gives one, and whether more may come.
    let mut each = |range, opens| {
        each(range, opens);
        left -= 1;
        left > 0
    };
    let bytes = line.as_bytes();
    let mut addresses = Addresses { line, at: 0 };
    // The first address that does not end before the run looked at.
    let mut next = addresses.next();
    let mut at = 0;
    while at < bytes.len() {
        if !path_byte(bytes[at]) {
            at += 1;
            continue;
        }
        let start = at;
        // Only a word with a dot or a slash in it can be a path.
        let mut parted = false;
        while at < bytes.len() && path_byte(bytes[at]) {
            parted |= matches!(bytes[at], b'.' | b'/');
            at += 1;
        }
        let end = at;
        if !parted {
            continue;
        }
        while let Some(address) = next.clone().filter(|address| address.end <= start) {
            if !each(address, Opens::Address) {
                return;
            }
            next = addresses.next();
        }
        // A run in an address is the address's.
        if next.as_ref().is_some_and(|address| address.start < end) {
            continue;
        }
        // The full stop that ends a sentence is not the file's.
        let mut token_end = end;
        while token_end > start && bytes[token_end - 1] == b'.' {
            token_end -= 1;
        }
        // After a colon is a scheme's rest or a line's number.
        if start > 0 && bytes[start - 1] == b':' || !is_path(&line[start..token_end]) {
            continue;
        }
        let (line_number, column_number, taken) = suffix(&line[token_end..]);
        let opens = Opens::Path {
            end: token_end,
            line: line_number,
            column: column_number,
        };
        if !each(start..token_end + taken, opens) {
            return;
        }
    }
    while let Some(address) = next {
        if !each(address, Opens::Address) {
            return;
        }
        next = addresses.next();
    }
}

/// The web addresses of a line, in order, as [`spans`] reads them.
struct Addresses<'a> {
    line: &'a str,
    /// Where to look on from.
    at: usize,
}

impl Iterator for Addresses<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Range<usize>> {
        let line = self.line;
        while let Some(index) = line[self.at..].find("http") {
            let start = self.at + index;
            self.at = start + 4;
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
            self.at = end.max(self.at);
            return Some(start..end);
        }
        self.at = line.len();
        None
    }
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

/// Whether `b` may be in a path [`spans`] reads.
fn path_byte(b: u8) -> bool {
    PATH_BYTES[usize::from(b)]
}

/// Which bytes may be in a path: ASCII letters, digits and `_ . ~ / @ + -`. A table, as every
/// byte of each reply's line drawn is asked.
const PATH_BYTES: [bool; 256] = {
    let mut table = [false; 256];
    let mut b = 0;
    while b < 256 {
        let byte = b as u8;
        table[b] = byte.is_ascii_alphanumeric()
            || matches!(byte, b'_' | b'.' | b'~' | b'/' | b'@' | b'+' | b'-');
        b += 1;
    }
    table
};

/// The line and column written at the start of `rest`, and how many bytes they take: `:L`,
/// `:L:C`, `#LL` or `#LL-LM`, `#LL-M`.
pub(super) fn suffix(rest: &str) -> (Option<usize>, Option<usize>, usize) {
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

/// Whether `token`, a run of path bytes, is shaped like a path: prose is left alone, so
/// `and/or`, `e.g`, `v1.2` and a mail address are not.
pub(super) fn is_path(token: &str) -> bool {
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
