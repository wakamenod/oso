//! What a line of Org text is, by its first characters, for the element reader.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.

use crate::org::list::{is_blank, unindented};

/// The affiliated keywords, as `org-element-affiliated-keywords` names them.
pub(super) const AFFILIATED: [&str; 12] = [
    "CAPTION", "DATA", "HEADER", "HEADERS", "LABEL", "NAME", "PLOT", "RESNAME", "RESULTS",
    "SOURCE", "SRCNAME", "TBLNAME",
];

/// The keywords that take a second value in brackets, `org-element-dual-keywords`.
pub(super) const DUAL: [&str; 2] = ["CAPTION", "RESULTS"];

pub(super) fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

pub(super) fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    starts_with_ignore_case(text, prefix).then(|| &text[prefix.len()..])
}

pub(super) fn is_planning(line: &str) -> bool {
    let rest = unindented(line).0;
    ["SCHEDULED:", "DEADLINE:", "CLOSED:"]
        .iter()
        .any(|word| rest.starts_with(word))
}

/// `:END:` alone, in any case.
pub(super) fn is_drawer_end(line: &str) -> bool {
    let rest = unindented(line).0;
    starts_with_ignore_case(rest, ":END:") && is_blank(&rest[5..])
}

/// `:NAME:` then a space and anything, or nothing.
pub(super) fn is_node_property(line: &str) -> bool {
    let rest = unindented(line).0;
    let Some(name) = rest.strip_prefix(':') else {
        return false;
    };
    let Some(close) = name.find(':') else {
        return false;
    };
    close > 0
        && !name[..close].contains([' ', '\t'])
        && (name[close + 1..].is_empty() || name[close + 1..].starts_with([' ', '\t']))
}

/// `:` then a space or nothing.
pub(super) fn is_fixed_width(rest: &str) -> bool {
    rest == ":" || rest.starts_with(": ")
}

/// `#` then a space or nothing.
pub(super) fn is_comment(rest: &str) -> bool {
    rest == "#" || rest.starts_with("# ")
}

/// Five dashes or more, alone.
pub(super) fn is_rule(rest: &str) -> bool {
    let dashes = rest.len() - rest.trim_start_matches('-').len();
    dashes >= 5 && is_blank(&rest[dashes..])
}

/// `[fn:LABEL]` at the line's start.
pub(super) fn is_footnote(line: &str) -> bool {
    let Some(label) = line.strip_prefix("[fn:") else {
        return false;
    };
    let close = label
        .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
        .unwrap_or(label.len());
    close > 0 && label[close..].starts_with(']')
}

/// `#+END_NAME` alone, the name in any case.
pub(super) fn is_block_end(line: &str, name: &str) -> bool {
    let rest = unindented(line).0;
    strip_prefix_ignore_case(rest, "#+END_")
        .and_then(|rest| strip_prefix_ignore_case(rest, name))
        .is_some_and(is_blank)
}

/// After `#+`, a key of characters that are not white space, then `:`.
pub(super) fn is_keyword(keyword: &str) -> bool {
    let word = keyword.find(char::is_whitespace).unwrap_or(keyword.len());
    keyword[..word].find(':').is_some_and(|colon| colon > 0)
}

/// After `#+`, the key of a keyword with a second value, `KEY[...]:`.
pub(super) fn dual_keyword(keyword: &str) -> Option<&str> {
    let open = keyword.find('[')?;
    let key = &keyword[..open];
    (!key.is_empty() && !key.contains(char::is_whitespace) && keyword[open..].contains("]:"))
        .then_some(key)
}

/// An affiliated keyword's line.
pub(super) fn is_affiliated(line: &str) -> bool {
    let Some(keyword) = unindented(line).0.strip_prefix("#+") else {
        return false;
    };
    let key_end = keyword.find([':', '[']).unwrap_or(keyword.len());
    let key = &keyword[..key_end];
    let after = &keyword[key_end..];
    let after = if after.starts_with('[') && DUAL.iter().any(|name| name.eq_ignore_ascii_case(key))
    {
        after.find("]:").map_or("", |close| &after[close + 1..])
    } else {
        after
    };
    let named = AFFILIATED.iter().any(|name| name.eq_ignore_ascii_case(key))
        || (starts_with_ignore_case(key, "ATTR_")
            && key.len() > 5
            && key[5..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    named && after.starts_with(':')
}
