//! Unified diffs, read line by line (ADR 0334): what each line of a diff is, where a hunk starts
//! on each side, and the path a file's header names, for highlighting, moving and visiting to
//! share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs: reading a diff
//! here applies nothing and reads no file.
//!
//! - A hunk's lines are known by its header's counts, as `patch` and `git apply` know them: a
//!   line inside a hunk is context, added, removed or `\ No newline at end of file`, whatever it
//!   starts with after that. So a commit message's `- item` before the first file, or a line of
//!   text between two files, stays plain.
//! - Outside a hunk, only the lines git and `diff` write before one are a file's header: `diff `,
//!   git's extended header lines, and a `--- ` line right above a `+++ ` line.
//! - Only the first [`HEAD`] bytes of a line are read, so a pass is linear in the number of
//!   lines, whatever their length.

use std::ops::Range;

use crate::rope::Rope;
use crate::sum_tree::Bias;

/// The most bytes of a line that are read: a hunk's header and a file's path fit.
pub const HEAD: usize = 1024;

/// What a line of a diff is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Text outside the files: a commit message, a mail's headers, or anything else.
    Plain,
    /// A line of a file's header: `diff --git`, `index`, `---`, `+++`, a mode, a rename.
    FileHeader,
    /// A hunk's header, `@@ -40,3 +40,7 @@`, and what follows it.
    HunkHeader,
    /// A line both sides have, with its ` `.
    Context,
    /// A line the new side puts in, with its `+`.
    Added,
    /// A line the new side takes out, with its `-`.
    Removed,
    /// `\ No newline at end of file`, after the line it says it of.
    NoNewline,
}

/// Where a hunk is on each side: its first line, from 1 (0 for an empty side), and its count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old: (u64, u64),
    pub new: (u64, u64),
}

/// The words that start a line of a file's header that is not `---` or `+++`: `diff`'s and
/// git's extended header lines.
const HEADER_WORDS: [&str; 14] = [
    "diff ",
    "index ",
    "old mode ",
    "new mode ",
    "deleted file mode ",
    "new file mode ",
    "copy from ",
    "copy to ",
    "rename from ",
    "rename to ",
    "similarity index ",
    "dissimilarity index ",
    "Binary files ",
    "Only in ",
];

/// The hunk a header line `@@ -a,b +c,d @@ …` gives, with a count of 1 where it has none.
pub fn hunk_header(line: &str) -> Option<Hunk> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    Some(Hunk {
        old: side(old)?,
        new: side(new)?,
    })
}

/// `12,3` as (12, 3), and `12` as (12, 1).
fn side(text: &str) -> Option<(u64, u64)> {
    let number = |digits: &str| {
        (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    };
    match text.split_once(',') {
        Some((start, count)) => Some((number(start)?, number(count)?)),
        None => Some((number(text)?, 1)),
    }
}

/// Whether `line` starts a line of a file's header other than `---` and `+++`.
pub fn is_header_word(line: &str) -> bool {
    HEADER_WORDS.iter().any(|word| line.starts_with(word))
}

/// Whether `line`, read on its own with the lines around it, `before` and `after`, is a line of
/// a file's header: a header word, or a `--- ` line above a `+++ ` line, or that `+++ ` line.
/// Moves and visits read lines this way, from the cursor outwards, with no pass from the first.
pub fn is_header_line(before: &str, line: &str, after: &str) -> bool {
    is_header_word(line)
        || (line.starts_with("--- ") && after.starts_with("+++ "))
        || (line.starts_with("+++ ") && before.starts_with("--- "))
}

/// Whether `line` may be a line of a hunk: context, removed, added, `\`, or empty.
pub fn is_hunk_line(line: &str) -> bool {
    matches!(
        line.as_bytes().first(),
        None | Some(b' ' | b'-' | b'+' | b'\\')
    )
}

/// Which side a `---` or `+++` line names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

/// The path a `--- PATH` or `+++ PATH` line names, and its side: up to a tab, which `diff`
/// writes before a time, with git's quotes taken off. `None` for `/dev/null`, a path git quoted
/// that does not read as UTF-8, and any other line.
pub fn header_path(line: &str) -> Option<(Side, String)> {
    let (side, rest) = if let Some(rest) = line.strip_prefix("--- ") {
        (Side::Old, rest)
    } else if let Some(rest) = line.strip_prefix("+++ ") {
        (Side::New, rest)
    } else {
        return None;
    };
    let path = match rest.strip_prefix('"') {
        Some(quoted) => unquote(quoted)?,
        None => rest
            .split('\t')
            .next()
            .unwrap_or(rest)
            .trim_end()
            .to_owned(),
    };
    (!path.is_empty() && path != "/dev/null").then_some((side, path))
}

/// A path git quoted, from after its opening `"`: its C escapes read, octal ones as bytes.
fn unquote(quoted: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut chars = quoted.bytes();
    while let Some(byte) = chars.next() {
        match byte {
            b'"' => return String::from_utf8(bytes).ok(),
            b'\\' => {
                let escaped = chars.next()?;
                bytes.push(match escaped {
                    b'n' => b'\n',
                    b't' => b'\t',
                    b'"' | b'\\' => escaped,
                    b'0'..=b'3' => {
                        let (a, b) = (chars.next()?, chars.next()?);
                        let digit = |d: u8| (b'0'..=b'7').contains(&d).then(|| d - b'0');
                        (escaped - b'0') * 64 + digit(a)? * 8 + digit(b)?
                    }
                    _ => return None,
                });
            }
            _ => bytes.push(byte),
        }
    }
    None
}

/// Whether a file's first lines say it is a unified diff, for a file whose name gives no mode:
/// it starts with `diff --git `, with the `From <commit>` line `git format-patch` writes, or with
/// a `--- ` line right above a `+++ ` line.
pub fn looks_like_diff(first: &str, second: &str) -> bool {
    let from = first.strip_prefix("From ").is_some_and(|rest| {
        let (id, date) = rest.split_once(' ').unwrap_or((rest, ""));
        id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) && !date.is_empty()
    });
    first.starts_with("diff --git ")
        || from
        || (first.starts_with("--- ") && second.starts_with("+++ "))
}

/// Reads a diff's lines in order, from its first, telling what each is.
#[derive(Clone, Debug, Default)]
pub struct Reader {
    /// The lines the hunk being read still has, on the old side and the new.
    left: (u64, u64),
    /// The last line was a `---` line of a file's header.
    after_old_path: bool,
}

impl Reader {
    /// A reader at a diff's first line.
    pub fn new() -> Self {
        Self::default()
    }

    /// What `line` is, the line after the last one read, given the start of the line after it,
    /// `next`.
    pub fn read(&mut self, line: &str, next: Option<&str>) -> Kind {
        let after_old_path = std::mem::take(&mut self.after_old_path);
        if self.left != (0, 0) {
            let (old, new) = &mut self.left;
            match line.as_bytes().first() {
                // An empty line is a context line whose space was taken off, as `patch` reads it.
                Some(b' ') | None => {
                    *old = old.saturating_sub(1);
                    *new = new.saturating_sub(1);
                    return Kind::Context;
                }
                Some(b'-') if *old > 0 => {
                    *old -= 1;
                    return Kind::Removed;
                }
                Some(b'+') if *new > 0 => {
                    *new -= 1;
                    return Kind::Added;
                }
                Some(b'\\') => return Kind::NoNewline,
                // The hunk ends short: the line is read as one outside it.
                _ => self.left = (0, 0),
            }
        }
        if let Some(hunk) = hunk_header(line) {
            self.left = (hunk.old.1, hunk.new.1);
            Kind::HunkHeader
        } else if line.starts_with("--- ") && next.is_some_and(|next| next.starts_with("+++ ")) {
            self.after_old_path = true;
            Kind::FileHeader
        } else if (after_old_path && line.starts_with("+++ ")) || is_header_word(line) {
            Kind::FileHeader
        } else if line.starts_with("\\ ") {
            Kind::NoNewline
        } else {
            Kind::Plain
        }
    }
}

/// Each line of `text`, without its break, and what it is, read from the first.
pub fn lines(text: &Rope) -> Lines<'_> {
    Lines {
        text,
        row: 0,
        rows: text.max_point().row + 1,
        reader: Reader::new(),
        head: String::new(),
        next: String::new(),
    }
}

/// The lines of a diff and what each is: [`lines`].
pub struct Lines<'a> {
    text: &'a Rope,
    row: usize,
    rows: usize,
    reader: Reader,
    head: String,
    next: String,
}

impl Iterator for Lines<'_> {
    type Item = (Range<usize>, Kind);

    fn next(&mut self) -> Option<Self::Item> {
        if self.row >= self.rows {
            return None;
        }
        let range = self.text.line_start(self.row)..self.text.line_end(self.row);
        if self.row == 0 {
            head_into(self.text, self.row, &mut self.head);
        } else {
            std::mem::swap(&mut self.head, &mut self.next);
        }
        let has_next = self.row + 1 < self.rows;
        if has_next {
            head_into(self.text, self.row + 1, &mut self.next);
        }
        let next = has_next.then_some(self.next.as_str());
        let kind = self.reader.read(&self.head, next);
        self.row += 1;
        Some((range, kind))
    }
}

/// The first [`HEAD`] bytes of line `row` of `text`, or fewer at a character's boundary, into
/// `out`, emptied first.
pub fn head_into(text: &Rope, row: usize, out: &mut String) {
    head_of(text, row, HEAD, out);
}

/// The first `most` bytes of line `row` of `text`, or fewer at a character's boundary, into
/// `out`, emptied first: none past the last line.
pub fn head_of(text: &Rope, row: usize, most: usize, out: &mut String) {
    out.clear();
    if row > text.max_point().row {
        return;
    }
    let start = text.line_start(row);
    let end = text.clip_offset(text.line_end(row).min(start + most), Bias::Left);
    for chunk in text.chunks_in_range(start..end) {
        out.push_str(chunk);
    }
}

mod source;

pub use source::{Source, source_at};

#[cfg(test)]
mod tests;
