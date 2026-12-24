//! What a line of a reply starts (ADR 0165, "The look: Markdown"): a heading, a list's item, a
//! rule, a fence or HTML.
//!
//! Must not depend on: anything but the line's text.

use super::place::Fence;
use super::{BLANK, is_blank};

/// The longest info string hidden with its fence.
const MAX_INFO: usize = 16;

/// The bytes of an ATX heading's `#`s and spaces, `None` for no heading or an empty one.
pub(super) fn heading(body: &str) -> Option<usize> {
    let rest = body.trim_start_matches('#');
    let level = body.len() - rest.len();
    let text = rest.trim_start_matches(' ');
    ((1..=6).contains(&level) && text.len() < rest.len() && !text.trim().is_empty())
        .then(|| body.len() - text.len())
}

/// The bytes of a list item's mark and spaces, 0 if `body` starts none or is an empty one.
pub(super) fn item(body: &str) -> usize {
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let rest = match digits {
        0 => body.strip_prefix(['-', '*', '+']),
        1..=9 => body[digits..].strip_prefix(['.', ')']),
        _ => None,
    };
    let Some(rest) = rest else {
        return 0;
    };
    let text = rest.trim_start_matches(' ');
    if text.len() == rest.len() || text.trim().is_empty() {
        return 0;
    }
    body.len() - text.len()
}

/// Whether `body` is a rule: three or more of one of `-`, `*` and `_`, and spaces.
pub(super) fn is_rule(body: &str) -> bool {
    let Some(mark) = body.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    body.chars().all(|c| c == mark || c == ' ') && body.chars().filter(|c| *c == mark).count() >= 3
}

/// Whether `body` starts an HTML tag or a comment.
pub(super) fn html(body: &str) -> bool {
    let mut chars = body.chars();
    chars.next() == Some('<')
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'))
        && !body.starts_with("<http")
}

/// The fence `body`, a line past its indent, opens, and its info string.
pub(super) fn opens(body: &str, indent: usize) -> Option<(Fence, &str)> {
    let mark = body.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let info = body.trim_start_matches(mark);
    let len = body.len() - info.len();
    // Three backticks on one line with their end are inline code.
    if len < 3 || (mark == '`' && info.contains('`')) {
        return None;
    }
    let fence = Fence {
        tilde: mark == '~',
        len,
        indent,
        drawn: false,
        quoted: false,
        start: 0,
    };
    Some((fence, info.trim_matches(BLANK)))
}

/// Whether `line` ends `fence`.
pub(super) fn closes(line: &str, fence: Fence) -> bool {
    let body = line.trim_start_matches(' ');
    let indent = line.len() - body.len();
    let rest = body.trim_start_matches(if fence.tilde { '~' } else { '`' });
    body.len() - rest.len() >= fence.len && is_blank(rest) && indent <= fence.indent + 3
}

/// Whether a fence's info string goes with its line: none, or one short word, a language.
pub(super) fn hidden_info(info: &str) -> bool {
    info.len() <= MAX_INFO
        && (info.bytes())
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'#' | b'-' | b'_'))
}
