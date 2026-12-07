//! The links to local image files on one line (ADR 0246, PR 8), as Org's `org-link-preview` and
//! markdown-mode's `markdown-display-inline-images` find them, written from their syntax, nothing
//! of either copied (ADR 0020).
//!
//! Must not depend on: the editor's or a buffer's state, files or the host: a line in, the
//! paths as written out, as byte ranges of the line.
//!
//! - Org: a link in brackets with no description, `[[file:P]]`, or `[[P]]` where `P` starts
//!   `/`, `./`, `../` or `~/`, as Org takes those for files; and a plain `file:P`. A search
//!   option, `::` and what follows, is not part of the path. Links in verbatim or code, or in a
//!   description, are not read.
//! - Markdown: `![alt](P)`, `![alt](<P> "title")`, outside code spans.
//! - Only a path whose extension is a picture's (ADR 0231), in any case, and never an address:
//!   a Markdown destination with a scheme, Org's other link types, a remote path in Emacs's
//!   way (`/method:host:path`), or a path that starts with two slashes or backslashes.

use std::ops::Range;

use crate::org::{Inline, inline};

/// The extensions of the pictures the view helper reads (ADR 0231): HEIC, HEIF and TIFF only on
/// macOS, where a file the helper cannot read shows no picture.
const EXTENSIONS: [&str; 11] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "heic", "heif", "tif", "tiff",
];

/// The paths of the pictures Org's links on `line` show, in order.
pub(super) fn org(line: &str) -> Vec<Range<usize>> {
    let spans = inline(line);
    let mut found: Vec<Range<usize>> = (spans.iter())
        .filter_map(|(_, kind)| match kind {
            Inline::Link {
                target,
                description: None,
            } => org_path(line, target.clone(), false),
            _ => None,
        })
        .collect();
    let mut from = 0;
    while let Some(at) = line.get(from..).and_then(|rest| rest.find("file:")) {
        let at = from + at;
        from = at + "file:".len();
        let inside = spans.iter().any(|(span, _)| span.contains(&at));
        let word = line[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        if inside || word {
            continue;
        }
        let end = plain_end(line, from);
        if let Some(path) = org_path(line, at..end, true) {
            found.push(path);
        }
        from = end.max(from);
    }
    found.sort_by_key(|path| path.start);
    found
}

/// Where a plain link whose path starts at `from` ends: at white space or a bracket, less the
/// punctuation that ends a sentence.
fn plain_end(line: &str, from: usize) -> usize {
    let bytes = line.as_bytes();
    let mut end = from;
    while let Some(&byte) = bytes.get(end) {
        if byte.is_ascii_whitespace() || matches!(byte, b'<' | b'>' | b'[' | b']' | b'(' | b')') {
            break;
        }
        end += 1;
    }
    while end > from && matches!(bytes[end - 1], b'.' | b',' | b';' | b':' | b'!' | b'?') {
        end -= 1;
    }
    end
}

/// The path of a picture Org link `target` of `line` names, without its search option: a
/// `file:` link's, or, in brackets unless `plain`, a path Org takes for a file's.
fn org_path(line: &str, target: Range<usize>, plain: bool) -> Option<Range<usize>> {
    let text = &line[target.clone()];
    let start = if text.starts_with("file:") {
        target.start + "file:".len()
    } else if !plain
        && ["/", "./", "../", "~/"]
            .iter()
            .any(|lead| text.starts_with(lead))
    {
        target.start
    } else {
        return None;
    };
    let rest = &line[start..target.end];
    let path = start..start + rest.find("::").unwrap_or(rest.len());
    local_picture(&line[path.clone()]).then_some(path)
}

/// The paths of the pictures Markdown's images on `line` show, in order.
pub(super) fn markdown(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 2,
            b'`' => {
                let run = run_of(bytes, at, b'`');
                at = closing_run(bytes, at + run, run).map_or(at + run, |close| close + run);
            }
            b'!' if bytes.get(at + 1) == Some(&b'[') => match image(line, at) {
                Some((end, path)) => {
                    if !has_scheme(&line[path.clone()]) && local_picture(&line[path.clone()]) {
                        found.push(path);
                    }
                    at = end;
                }
                None => at += 2,
            },
            _ => at += 1,
        }
    }
    found
}

/// How many `byte`s run from `at`.
fn run_of(bytes: &[u8], at: usize, byte: u8) -> usize {
    bytes[at..].iter().take_while(|&&each| each == byte).count()
}

/// Where a run of exactly `length` backticks starts at `from` or after it, closing a code span.
fn closing_run(bytes: &[u8], from: usize, length: usize) -> Option<usize> {
    let mut at = from;
    while at < bytes.len() {
        if bytes[at] == b'`' {
            let run = run_of(bytes, at, b'`');
            if run == length {
                return Some(at);
            }
            at += run;
        } else {
            at += 1;
        }
    }
    None
}

/// The image `![alt](destination "title")` at `at`: its end and its destination.
fn image(line: &str, at: usize) -> Option<(usize, Range<usize>)> {
    let bytes = line.as_bytes();
    let close = alt_end(bytes, at + 2)?;
    if bytes.get(close + 1) != Some(&b'(') {
        return None;
    }
    let mut at = skip_blanks(bytes, close + 2);
    let path = if bytes.get(at) == Some(&b'<') {
        let end = at + 1 + bytes[at + 1..].iter().position(|&byte| byte == b'>')?;
        let path = at + 1..end;
        at = end + 1;
        path
    } else {
        let start = at;
        let mut depth = 0usize;
        while let Some(&byte) = bytes.get(at) {
            match byte {
                b'(' => depth += 1,
                b')' if depth == 0 => break,
                b')' => depth -= 1,
                _ if byte.is_ascii_whitespace() => break,
                _ => {}
            }
            at += 1;
        }
        start..at
    };
    at = skip_blanks(bytes, at);
    if let Some(&quote @ (b'"' | b'\'')) = bytes.get(at) {
        at += 1 + bytes[at + 1..].iter().position(|&byte| byte == quote)? + 1;
        at = skip_blanks(bytes, at);
    }
    (bytes.get(at) == Some(&b')') && !path.is_empty()).then_some((at + 1, path))
}

/// The `]` that ends an image's alt text starting at `from`, brackets inside it paired and
/// escaped ones passed over.
fn alt_end(bytes: &[u8], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = from;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'\\' => at += 1,
            b'[' => depth += 1,
            b']' if depth == 0 => return Some(at),
            b']' => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    None
}

fn skip_blanks(bytes: &[u8], mut at: usize) -> usize {
    while bytes
        .get(at)
        .is_some_and(|&byte| byte == b' ' || byte == b'\t')
    {
        at += 1;
    }
    at
}

/// Whether a Markdown destination is an address: a scheme of two or more characters, a letter
/// then letters, digits, `+`, `-` or `.`, and a colon.
fn has_scheme(path: &str) -> bool {
    let Some((scheme, _)) = path.split_once(':') else {
        return false;
    };
    scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Whether `path` names a local picture by its extension: not empty, not remote in Emacs's way
/// (`/method:host:path`), and not starting with two slashes or backslashes.
fn local_picture(path: &str) -> bool {
    if path.starts_with("//") || path.starts_with("\\\\") {
        return false;
    }
    let remote = path.strip_prefix('/').is_some_and(|rest| {
        rest.split('/')
            .next()
            .is_some_and(|first| first.contains(':'))
    });
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let picture = name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty() && EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(extension))
    });
    !remote && picture
}

#[cfg(test)]
mod tests;
