//! What one line looks like on its own, before the lines around it say whether a block or a
//! drawer it opens is closed: Org's line syntax, written from its syntax document.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! Every test reads the line once, from its start or its end, so a line costs its length.

use std::ops::Range;

/// What a line looks like on its own. Ranges are bytes in the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    /// `*`s at the line's start followed by a space.
    Heading {
        level: usize,
        todo: Option<Range<usize>>,
        tags: Option<Range<usize>>,
    },
    /// `#+begin_NAME`, ignoring case, followed by white space or the line's end.
    BlockBegin { name: Range<usize> },
    /// `#+end_NAME` and nothing after but white space.
    BlockEnd { name: Range<usize> },
    /// `:NAME:` alone, `:END:` excepted.
    DrawerBegin { properties: bool },
    /// `:END:` alone, ignoring case. It is also a drawer's start where no drawer is open, as in
    /// Org.
    DrawerEnd,
    /// `#+KEY:` followed by a space or the line's end.
    Keyword,
    /// `#` followed by a space or the line's end.
    Comment,
    /// `|` first.
    TableRow,
    /// A bullet: `-`, `+`, `*` (indented, else a heading), `N.` or `N)`, followed by white
    /// space or the line's end.
    ListItem,
    /// Anything else.
    Text,
}

/// The default TODO keywords, as Org's `org-todo-keywords` gives them.
const TODO_KEYWORDS: [&str; 2] = ["TODO", "DONE"];

/// The names of the blocks whose lines are their text, not Org: lesser blocks.
const RAW_BLOCKS: [&str; 5] = ["src", "example", "export", "comment", "verse"];

/// Whether a block of this name holds raw lines, ignoring ASCII case.
pub(super) fn is_raw(name: &str) -> bool {
    RAW_BLOCKS.iter().any(|raw| name.eq_ignore_ascii_case(raw))
}

fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

/// The line without the spaces and tabs it starts with, and how many it had.
fn indented(line: &str) -> (usize, &str) {
    let rest = line.trim_start_matches([' ', '\t']);
    (line.len() - rest.len(), rest)
}

/// Whether the text from `at` holds only spaces and tabs.
fn blank_from(line: &str, at: usize) -> bool {
    line.as_bytes()
        .get(at..)
        .is_none_or(|rest| rest.iter().all(|&b| is_blank(b)))
}

/// `prefix` at the start of `text`, ignoring ASCII case.
fn starts_with_ignoring_case(text: &str, prefix: &str) -> bool {
    text.as_bytes()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// What `line` looks like on its own.
pub(super) fn shape(line: &str) -> Shape {
    if let Some(heading) = heading(line) {
        return heading;
    }
    let (indent, rest) = indented(line);
    let bytes = rest.as_bytes();
    match bytes.first() {
        Some(b'#') => hash(line, indent),
        Some(b':') => drawer(rest),
        Some(b'|') => Shape::TableRow,
        Some(b'-' | b'+') if bullet_end(bytes, 1) => Shape::ListItem,
        Some(b'*') if indent > 0 && bullet_end(bytes, 1) => Shape::ListItem,
        Some(b'0'..=b'9') => {
            let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            if matches!(bytes.get(digits), Some(b'.' | b')')) && bullet_end(bytes, digits + 1) {
                Shape::ListItem
            } else {
                Shape::Text
            }
        }
        _ => Shape::Text,
    }
}

/// Whether a bullet ending before `at` is followed by white space or the line's end.
fn bullet_end(bytes: &[u8], at: usize) -> bool {
    bytes.get(at).is_none_or(|&b| is_blank(b))
}

fn heading(line: &str) -> Option<Shape> {
    let bytes = line.as_bytes();
    let level = bytes.iter().take_while(|&&b| b == b'*').count();
    if level == 0 || bytes.get(level) != Some(&b' ') {
        return None;
    }
    // The title, then the tags, are read back from the end, so the line is read once.
    let end = line.trim_end_matches([' ', '\t']).len();
    let tags = tags(line, level, end);
    let title_end = tags.as_ref().map_or(end, |tags| tags.start);
    let mut at = level;
    while at < title_end && bytes[at] == b' ' {
        at += 1;
    }
    let word_end = bytes[at..title_end]
        .iter()
        .position(|&b| is_blank(b))
        .map_or(title_end, |n| at + n);
    let todo = TODO_KEYWORDS
        .contains(&&line[at..word_end])
        .then_some(at..word_end);
    Some(Shape::Heading { level, todo, tags })
}

/// The tags at the end of a heading, `:a:b:` after white space, ending at `end`.
fn tags(line: &str, level: usize, end: usize) -> Option<Range<usize>> {
    let bytes = line.as_bytes();
    let start = bytes[..end]
        .iter()
        .rposition(|&b| is_blank(b))
        .map_or(0, |n| n + 1);
    // The stars and the space after them come first.
    if start <= level {
        return None;
    }
    let word = &line[start..end];
    let allowed = |c: char| c.is_alphanumeric() || matches!(c, '_' | '@' | '#' | '%' | ':');
    (word.len() >= 3 && word.starts_with(':') && word.ends_with(':') && word.chars().all(allowed))
        .then_some(start..end)
}

/// A line whose first byte after its indentation, at `indent`, is `#`.
fn hash(line: &str, indent: usize) -> Shape {
    let rest = &line[indent..];
    if starts_with_ignoring_case(rest, "#+begin_") {
        let from = indent + "#+begin_".len();
        let len = line.as_bytes()[from..]
            .iter()
            .position(|b| b.is_ascii_whitespace())
            .unwrap_or(line.len() - from);
        if len > 0 {
            return Shape::BlockBegin {
                name: from..from + len,
            };
        }
    }
    if starts_with_ignoring_case(rest, "#+end_") {
        let from = indent + "#+end_".len();
        let len = line.as_bytes()[from..]
            .iter()
            .position(|b| b.is_ascii_whitespace())
            .unwrap_or(line.len() - from);
        if len > 0 && blank_from(line, from + len) {
            return Shape::BlockEnd {
                name: from..from + len,
            };
        }
    }
    let bytes = rest.as_bytes();
    if bytes.get(1) == Some(&b'+') {
        // `#+KEY:` and a space or the end, the key at least one byte of no white space. A key
        // may hold colons: the one that counts is followed by a space or the end.
        let word = &rest[2..];
        let (key, after) = match word.find(char::is_whitespace) {
            Some(n) => (&word[..n], word.as_bytes().get(n).copied()),
            None => (word, None),
        };
        if key.len() >= 2 && key.ends_with(':') && matches!(after, None | Some(b' ')) {
            return Shape::Keyword;
        }
        return Shape::Text;
    }
    match bytes.get(1) {
        None | Some(b' ') => Shape::Comment,
        _ => Shape::Text,
    }
}

/// A line whose first byte after its indentation is `:`; `rest` starts there.
fn drawer(rest: &str) -> Shape {
    let trimmed = rest.trim_end_matches([' ', '\t']);
    let Some(name) = trimmed
        .strip_prefix(':')
        .and_then(|inner| inner.strip_suffix(':'))
    else {
        return Shape::Text;
    };
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return Shape::Text;
    }
    if name.eq_ignore_ascii_case("end") {
        Shape::DrawerEnd
    } else {
        Shape::DrawerBegin {
            properties: name.eq_ignore_ascii_case("properties"),
        }
    }
}

/// Whether a line in a property drawer is a property: `:KEY:` or `:KEY: VALUE`, the key's
/// word starting and ending with a colon, `:KEY+:` among them.
pub(super) fn is_property(line: &str) -> bool {
    let (_, rest) = indented(line);
    let word = rest.find([' ', '\t']).map_or(rest, |n| &rest[..n]);
    word.len() >= 3 && word.starts_with(':') && word.ends_with(':')
}
