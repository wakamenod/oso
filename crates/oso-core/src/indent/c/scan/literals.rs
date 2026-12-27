//! Reading what is not code in a line of C or C++ (ADR 0215): strings and characters, C++'s
//! raw strings, `/* */` comments, and the lines a `\` at a line's end goes on to; and where a
//! line that starts inside one of them has its code start.
//!
//! Must not depend on: `buffer`; it reads one line's text.

use super::super::{C, Inside, RAW_DELIMITER};
use super::Scan;
use crate::indent::pass::Columns;

impl<const CPP: bool, const OBJC: bool> C<CPP, OBJC> {
    /// Where code starts on a line that starts inside a comment or string, or none if the
    /// line is all inside it.
    pub(super) fn past_inside(&mut self, bytes: &[u8], indent: usize) -> Option<usize> {
        match self.inside {
            Inside::Code => Some(0),
            Inside::Continued => {
                if !ends_with_backslash(bytes) {
                    self.inside = Inside::Code;
                }
                None
            }
            Inside::Comment { slash, text, .. } => {
                let line = bytes.trim_ascii_start();
                if !line.is_empty() {
                    self.inside = Inside::Comment {
                        slash,
                        text,
                        first: false,
                        star: line.starts_with(b"*").then_some(indent),
                    };
                }
                let end = find(bytes, 0, b"*/")?;
                self.inside = Inside::Code;
                Some(end + 2)
            }
            Inside::Quoted(quote) => {
                let end = quote_end(bytes, 0, quote);
                if end.is_some() || !ends_with_backslash(bytes) {
                    self.inside = Inside::Code;
                }
                end
            }
            Inside::Raw { delimiter, len } => {
                let end = raw_end(bytes, 0, &delimiter[..usize::from(len)])?;
                self.inside = Inside::Code;
                Some(end)
            }
        }
    }

    /// A `/*` comment: past it if it closes on its line, or into it.
    pub(super) fn block_comment(&mut self, scan: &mut Scan<'_>) -> bool {
        if let Some(end) = find(scan.bytes, scan.at + 2, b"*/") {
            if scan.first && scan.lead.is_none() {
                scan.lead = Some(scan.columns.at(scan.at));
            }
            scan.at = end + 2;
            return true;
        }
        self.inside = comment_at(scan.bytes, scan.at, &mut scan.columns);
        false
    }

    /// A string or a character to its closing `quote`. Returns false if it goes on past the
    /// line.
    pub(super) fn quoted(&mut self, scan: &mut Scan<'_>, quote: u8) -> bool {
        match quote_end(scan.bytes, scan.at, quote) {
            Some(end) => {
                scan.at = end;
                true
            }
            None => {
                if ends_with_backslash(scan.bytes) {
                    self.inside = Inside::Quoted(quote);
                }
                false
            }
        }
    }

    /// A raw string from its `"`: past it if it closes on its line, or into it.
    pub(super) fn raw_string(&mut self, scan: &mut Scan<'_>) -> bool {
        let open = scan.at + 1;
        let paren = scan.bytes[open..]
            .iter()
            .take(RAW_DELIMITER + 1)
            .position(|&byte| byte == b'(');
        let Some(paren) = paren else {
            // No delimiter that fits: read it as a plain string.
            scan.at += 1;
            return self.quoted(scan, b'"');
        };
        let delimiter = &scan.bytes[open..open + paren];
        if let Some(end) = raw_end(scan.bytes, open + paren + 1, delimiter) {
            scan.at = end;
            return true;
        }
        let mut kept = [0; RAW_DELIMITER];
        kept[..delimiter.len()].copy_from_slice(delimiter);
        self.inside = Inside::Raw {
            delimiter: kept,
            len: u8::try_from(delimiter.len()).unwrap_or(0),
        };
        false
    }
}

/// The comment a `/*` at `open` that does not close on its line starts: its lines go under
/// the first text after `/*` and its stars, if any.
pub(super) fn comment_at(bytes: &[u8], open: usize, columns: &mut Columns<'_>) -> Inside {
    let slash = columns.at(open);
    let after = &bytes[open + 2..];
    let text_at = after
        .iter()
        .position(|&byte| !matches!(byte, b' ' | b'\t' | b'*'))
        .map(|at| open + 2 + at);
    Inside::Comment {
        slash,
        text: text_at.map(|at| columns.at(at)),
        first: true,
        star: None,
    }
}

/// Where a `/*` that does not close on the line starts, past any that do and any `//`, on a
/// preprocessor line.
pub(super) fn open_comment(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    loop {
        let open = find(bytes, at, b"/*")?;
        if find(&bytes[..open], at, b"//").is_some() {
            return None;
        }
        match find(bytes, open + 2, b"*/") {
            Some(end) => at = end + 2,
            None => return Some(open),
        }
    }
}

/// Where a string or a character quoted by `quote` ends, past its closing quote, reading
/// from `from`, inside it.
pub(super) fn quote_end(bytes: &[u8], from: usize, quote: u8) -> Option<usize> {
    let mut at = from;
    while let Some(&byte) = bytes.get(at) {
        at += 1;
        match byte {
            b'\\' => at += 1,
            _ if byte == quote => return Some(at),
            _ => {}
        }
    }
    None
}

/// Where a raw string whose delimiter is `delimiter` ends, past its `)delimiter"`, looking
/// from `from`.
pub(super) fn raw_end(bytes: &[u8], from: usize, delimiter: &[u8]) -> Option<usize> {
    let mut at = from;
    while let Some(paren) = bytes.get(at..)?.iter().position(|&byte| byte == b')') {
        let after = at + paren + 1;
        let rest = &bytes[after..];
        if rest.starts_with(delimiter) && rest.get(delimiter.len()) == Some(&b'"') {
            return Some(after + delimiter.len() + 1);
        }
        at = after;
    }
    None
}

/// Whether `bytes` ends with a `\`, which goes on to the next line.
pub(super) fn ends_with_backslash(bytes: &[u8]) -> bool {
    bytes.trim_ascii_end().ends_with(b"\\")
}

/// Where `needle` starts in `hay` at or past `from`.
pub(super) fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| from + at)
}
