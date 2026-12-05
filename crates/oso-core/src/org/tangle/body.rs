//! A src block's body as Org tangles it: comma escapes removed, the common indentation removed
//! as Org measures it (a tab to the next multiple of 8), and blank space trimmed at both ends.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! Written from Org 9.8.10's observed behaviour; no Org Lisp is copied. Each function reads its
//! text a fixed number of times.

/// Removes the first comma of each line that starts with optional spaces and tabs, then one or
/// more commas, then `*` or `#+`.
pub(super) fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        let rest = &line[indent..];
        let commas = rest.len() - rest.trim_start_matches(',').len();
        let after = &rest[commas..];
        if commas > 0 && (after.starts_with('*') || after.starts_with("#+")) {
            out.push_str(&line[..indent]);
            out.push_str(&rest[1..]);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// White space as Org's indentation measure reads it, in a buffer of no mode.
fn is_white(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\x0c' | '\r' | ' ' | '\u{a0}' | '\u{2000}'
            ..='\u{200b}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// The column after a line's leading spaces and tabs, and their length in bytes.
fn indentation(line: &str) -> (usize, usize) {
    let mut column = 0;
    let mut bytes = 0;
    for c in line.chars() {
        match c {
            ' ' => column += 1,
            '\t' => column = (column / 8 + 1) * 8,
            _ => break,
        }
        bytes += 1;
    }
    (column, bytes)
}

/// `text` without its lines' common indentation, as Org removes it: none when a line with
/// text starts at column 0, and none at all when a line is indented less than the rest and is
/// not blank. A tab across the cut is kept whole.
pub(super) fn remove_indentation(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut least: Option<usize> = None;
    for line in &lines {
        let (column, bytes) = indentation(line);
        let counts = line[bytes..].chars().next().is_some_and(|c| !is_white(c));
        if counts {
            if column == 0 {
                return text.to_owned();
            }
            least = Some(least.map_or(column, |l| l.min(column)));
        }
    }
    // With no line to measure, Org cuts more than any line holds: blank lines lose their
    // spaces, and any other line stops the cut.
    let cut = least.unwrap_or(usize::MAX);
    let mut out = String::with_capacity(text.len());
    // A text ending in a line break has no last line to cut.
    let last = if text.ends_with('\n') {
        lines.len() - 1
    } else {
        lines.len()
    };
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if index >= last {
            out.push_str(line);
            continue;
        }
        let (column, bytes) = indentation(line);
        if column < cut {
            if bytes == line.len() {
                continue;
            }
            return text.to_owned();
        }
        out.push_str(&line[cut_at(line, cut)..]);
    }
    out
}

/// Where the text after column `cut` starts: past the spaces and tabs that end at or before it,
/// so a tab across it is kept.
fn cut_at(line: &str, cut: usize) -> usize {
    let mut column = 0;
    for (at, c) in line.char_indices() {
        if column >= cut {
            return at;
        }
        let next = match c {
            ' ' => column + 1,
            '\t' => (column / 8 + 1) * 8,
            _ => return at,
        };
        if next > cut {
            return at;
        }
        column = next;
    }
    line.len()
}

/// `text` without the spaces, tabs, line feeds and carriage returns it ends with, and those it
/// starts with; with `keep_lead`, only its leading blank lines.
pub(super) fn trim(text: &str, keep_lead: bool) -> &str {
    let text = text.trim_end_matches([' ', '\t', '\n', '\r']);
    if !keep_lead {
        return text.trim_start_matches([' ', '\t', '\n', '\r']);
    }
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b' ' | b'\t' => at += 1,
            b'\n' => {
                at += 1;
                start = at;
            }
            _ => break,
        }
    }
    &text[start..]
}
