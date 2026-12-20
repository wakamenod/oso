//! What a line of a reply starts (ADR 0165, "The look: Markdown"): a heading, a list's item, a
//! rule or HTML.
//!
//! Must not depend on: anything but the line's text.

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
