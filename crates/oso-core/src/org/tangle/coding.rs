//! The coding a text names for itself, as Emacs reads it when it reads or writes the text:
//! `coding:` in a `-*-` line on the first line (the second after `#!`) or in a Local
//! Variables block at the end, an XML declaration's `encoding`, and an HTML `<meta charset>`.
//! Emacs writes a tangled target in the coding it names, and reads an Org file in the coding
//! it names; oso reads and writes UTF-8 with LF line breaks, so any other is refused.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

/// Whether a coding name is UTF-8 with LF line breaks.
pub(super) fn is_utf8(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "utf-8" || name == "utf-8-unix"
}

/// The entries of the `-*-` line of `text`, if it has one, as `(key, value)` pairs, a lone
/// word being the mode.
pub(super) fn cookie(text: &str) -> Option<Vec<(String, String)>> {
    let mut lines = text.split('\n');
    let mut line = lines.next()?;
    if line.starts_with("#!") {
        line = lines.next()?;
    }
    let start = line.find("-*-")? + 3;
    let len = line[start..].find("-*-")?;
    let inner = line[start..start + len].trim();
    if !inner.contains(':') {
        return Some(vec![("mode".to_owned(), inner.to_owned())]);
    }
    Some(
        inner
            .split(';')
            .filter_map(|entry| {
                let (key, value) = entry.split_once(':')?;
                Some((key.trim().to_ascii_lowercase(), value.trim().to_owned()))
            })
            .collect(),
    )
}

/// Whether the last 3,000 characters of `text` hold a Local Variables block.
pub(super) fn local_variables(text: &str) -> Option<usize> {
    let tail = tail_start(text);
    text[tail..]
        .to_ascii_lowercase()
        .find("local variables:")
        .map(|at| tail + at)
}

/// Where the last 3,000 characters of `text` start.
fn tail_start(text: &str) -> usize {
    text.char_indices().rev().nth(2999).map_or(0, |(at, _)| at)
}

/// Whether Emacs writes `text` as UTF-8 with LF line breaks: no coding named other than that.
/// A name Emacs does not know counts as another, so the check refuses more, never less.
pub(super) fn writes_utf8(text: &str) -> bool {
    // A byte order mark, and compiled Lisp's header, which Emacs reads as codings.
    if text.starts_with('\u{feff}') || text.starts_with(";ELC") {
        return false;
    }
    if let Some(entries) = cookie(text)
        && entries
            .iter()
            .any(|(key, value)| key == "coding" && !is_utf8(value))
    {
        return false;
    }
    if let Some(at) = local_variables(text) {
        let lower = text[at..].to_ascii_lowercase();
        if let Some(found) = lower.find("coding:") {
            let value = lower[found + "coding:".len()..]
                .split_whitespace()
                .next()
                .unwrap_or("");
            if !is_utf8(value) {
                return false;
            }
        }
    }
    xml_utf8(text) && html_utf8(text)
}

/// Whether an XML declaration `text` starts with, if any, names UTF-8 or nothing: Emacs reads
/// and writes a file that starts with one in the coding its `encoding` names.
pub(super) fn xml_utf8(text: &str) -> bool {
    let head = text.trim_start();
    if !starts_ignoring_case(head, "<?xml") {
        return true;
    }
    let Some(end) = head.find("?>") else {
        return true;
    };
    let decl = head[..end].to_ascii_lowercase();
    let Some(at) = decl.find("encoding=") else {
        return true;
    };
    let rest = &decl[at + "encoding=".len()..];
    let Some(rest) = rest.strip_prefix(['"', '\'']) else {
        return true;
    };
    rest.find(['"', '\''])
        .is_none_or(|close| is_utf8(&rest[..close]))
}

/// Whether an HTML document's `<meta charset>`, if any, names UTF-8. Emacs reads one only in a
/// text that starts with `<html` or `<!doctype html`, and only up to `</head>` or else in the
/// first ten lines. Each tag is read once, so the check costs the text's length.
fn html_utf8(text: &str) -> bool {
    let head = text.trim_start();
    let doctype = starts_ignoring_case(head, "<!doctype")
        && head["<!doctype".len()..]
            .trim_start()
            .get(..4)
            .is_some_and(|w| w.eq_ignore_ascii_case("html"));
    if !(starts_ignoring_case(head, "<html") || doctype) {
        return true;
    }
    let lower = head.to_ascii_lowercase();
    let end = lower.find("</head>").map_or_else(
        || {
            lower
                .match_indices('\n')
                .nth(9)
                .map_or(lower.len(), |(at, _)| at)
        },
        |at| at + "</head>".len(),
    );
    let region = &lower[..end];
    let mut from = 0;
    while let Some(at) = region[from..].find("<meta") {
        let start = from + at;
        let close = region[start..]
            .find('>')
            .map_or(region.len(), |gt| start + gt);
        let tag = &region[start..close];
        if let Some(found) = tag.find("charset=") {
            let value = tag[found + "charset=".len()..].trim_start_matches(['"', '\'']);
            let value = value
                .split(|c: char| matches!(c, '"' | '\'' | '/' | '>') || c.is_whitespace())
                .next()
                .unwrap_or("");
            if !is_utf8(value) {
                return false;
            }
        }
        if close == region.len() {
            break;
        }
        from = close;
    }
    true
}

/// Whether `text` starts with `prefix`, ignoring ASCII case.
fn starts_ignoring_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}
