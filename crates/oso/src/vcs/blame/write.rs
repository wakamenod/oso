//! Writing an annotation's text (ADR 0209): each line of the file after its columns in Emacs's
//! shape, `HASH (AUTHOR DATE LINE) `, with the file's name after the short id when some line
//! came from another name of the file, and each line's own text in its commit's age's face, as
//! Emacs's `vc-annotate` colours what follows the columns and leaves them in the text's.
//!
//! Must not depend on: `app`, `dispatch`, `commands`, git or the file system; [`lay`] is a pure
//! function of what was read.
//!
//! - Line `n` of the text is line `n` of the file, so that the gutter's numbers are the file's
//!   and `RET` goes to the same line.
//! - The columns are as wide on every line: the author cut or padded to the widest author's
//!   cells, at most [`AUTHOR`], as `git blame` aligns them, the name to at most [`NAME`], the
//!   line's number right-aligned to the last one's. Names and authors are escaped on one line,
//!   so that no commit can draw a line of its own. An empty line ends at `)`, with no space
//!   after it to show as trailing whitespace.
//! - A line no commit has says `uncommitted` in place of its author and date, in a face of its
//!   own, as is its text; its id and name are blank.
//! - What a line names, its commit and the file's name there, is the table's ([`Built`]),
//!   never the text's (step 2).

use std::io::Write as _;
use std::sync::Arc;

use oso_core::display_map::cell::classify;
use oso_core::load::{Builder, LoadSnapshot};
use oso_core::syntax::{Highlight, Highlights};

use super::{AGES, Blame, Commit};
use crate::dired::rows::{decoded_len, push_name};

/// The faces of the ages, the newest first.
const FACES: [Highlight; AGES] = [
    Highlight::GitAge0,
    Highlight::GitAge1,
    Highlight::GitAge2,
    Highlight::GitAge3,
    Highlight::GitAge4,
    Highlight::GitAge5,
    Highlight::GitAge6,
    Highlight::GitAge7,
    Highlight::GitAge8,
    Highlight::GitAge9,
    Highlight::GitAge10,
    Highlight::GitAge11,
    Highlight::GitAge12,
    Highlight::GitAge13,
    Highlight::GitAge14,
    Highlight::GitAge15,
    Highlight::GitAge16,
    Highlight::GitAge17,
];

/// The characters of a commit's id shown.
const ID: usize = 8;
/// The cells of a date, `YYYY-MM-DD`.
const DATE: usize = 10;
/// The most cells an author takes.
pub(crate) const AUTHOR: usize = 12;
/// The most cells a file's name takes.
pub(crate) const NAME: usize = 24;
/// What a line no commit has says in the columns.
pub(crate) const UNCOMMITTED: &str = "uncommitted";

/// An annotation's text, highlights and table.
pub(crate) struct Laid {
    pub(crate) text: LoadSnapshot,
    pub(crate) highlights: Highlights,
    pub(crate) built: Arc<Built>,
}

/// What an annotation's lines are, kept with its text so that a line can be told back into
/// its commit (step 2).
#[derive(Debug, Default)]
pub(crate) struct Built {
    /// Each line's commit and name, in `commits` and `names`, and its line in that commit.
    lines: Vec<(u32, u32, u32)>,
    commits: Vec<Commit>,
    names: Vec<Vec<u8>>,
}

/// What a line of an annotation is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct At<'a> {
    pub(crate) commit: &'a Commit,
    /// The file's name in the commit.
    pub(crate) name: &'a [u8],
    /// The line's line in the commit's file, from 1.
    pub(crate) orig: u32,
}

impl Built {
    /// What the line `line` is, if it is one of the file's.
    pub(crate) fn line(&self, line: usize) -> Option<At<'_>> {
        let (commit, name, orig) = *self.lines.get(line)?;
        let commit = self.commits.get(usize::try_from(commit).ok()?)?;
        let name = self.names.get(usize::try_from(name).ok()?)?;
        Some(At { commit, name, orig })
    }
}

/// The text of `blame`, the file git names `path`, its columns shown if `columns`; `date`
/// gives each commit's date, from its time.
pub(crate) fn lay(
    blame: &Blame,
    path: &[u8],
    columns: bool,
    date: &mut impl FnMut(i64) -> String,
) -> Laid {
    let ages = blame.ages();
    let dates: Vec<String> = (blame.commits.iter())
        .map(|commit| date(commit.time))
        .collect();
    // The name column only when some line came from another name of the file.
    let renamed = (blame.lines.iter()).any(|line| blame.names[line.name] != path);
    let name_cells = if renamed {
        (blame.lines.iter())
            .map(|line| cells(&escaped(&blame.names[line.name])))
            .max()
            .unwrap_or(0)
            .min(NAME)
    } else {
        0
    };
    // The authors as wide as the widest, up to [`AUTHOR`], as `git blame` aligns them.
    let author_cells = (blame.commits.iter())
        .filter(|commit| !commit.uncommitted)
        .map(|commit| cells(&escaped(&commit.author)))
        .max()
        .unwrap_or(0)
        .min(AUTHOR);
    // The line's number, right-aligned to the last one's, as `git blame` writes it.
    let digits = blame.lines.len().max(1).to_string().len();
    let mut bytes = Vec::new();
    let mut runs: Vec<(usize, Option<Highlight>)> = Vec::with_capacity(blame.lines.len() * 2);
    for (number, line) in (1..).zip(&blame.lines) {
        let face = match ages[line.commit] {
            Some(age) => FACES[age.min(AGES - 1)],
            None => Highlight::GitUncommitted,
        };
        if columns {
            let name = renamed.then(|| (&blame.names[line.name][..], name_cells));
            let date = &dates[line.commit];
            let numbered = (&blame.commits[line.commit], number, (digits, author_cells));
            write_columns(&mut bytes, &mut runs, numbered, name, date, face);
            // The space before the text, but on an empty line, where it would be trailing
            // whitespace.
            if !line.text.is_empty() {
                bytes.push(b' ');
                push(&mut runs, b" ", None);
            }
        }
        // Only the line's own text takes its age, as Emacs colours what follows the columns.
        let start = bytes.len();
        bytes.extend_from_slice(&line.text);
        push(&mut runs, &bytes[start..], Some(face));
        bytes.push(b'\n');
        push(&mut runs, b"\n", None);
    }
    let mut builder = Builder::new(None, Default::default());
    builder.push(&bytes);
    builder.finish();
    let text = builder.snapshot();
    let len = text.text().len();
    let mut highlights = Highlights::new(len);
    debug_assert_eq!(runs.iter().map(|(run, _)| run).sum::<usize>(), len);
    highlights.replace(0..len, runs);
    let index = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
    let built = Built {
        lines: (blame.lines.iter())
            .map(|line| (index(line.commit), index(line.name), line.orig))
            .collect(),
        commits: blame.commits.clone(),
        names: blame.names.clone(),
    };
    Laid {
        text,
        highlights,
        built: Arc::new(built),
    }
}

/// Writes the columns of a line, `HASH [NAME] (AUTHOR DATE LINE)`, its commit's, its number,
/// and the cells of the numbers and the authors given, into `bytes`, and their runs: in the
/// text's own face, but for `uncommitted`, in `face`. `name` is the file's name there and its
/// column's cells, when shown.
fn write_columns(
    bytes: &mut Vec<u8>,
    runs: &mut Vec<(usize, Option<Highlight>)>,
    (commit, number, (digits, author)): (&Commit, usize, (usize, usize)),
    name: Option<(&[u8], usize)>,
    date: &str,
    face: Highlight,
) {
    let start = bytes.len();
    if commit.uncommitted {
        bytes.resize(start + ID, b' ');
    } else {
        bytes.extend_from_slice(commit.id.get(..ID).unwrap_or(&commit.id).as_bytes());
    }
    if let Some((name, cells)) = name {
        bytes.push(b' ');
        let name = if commit.uncommitted {
            Vec::new()
        } else {
            escaped(name)
        };
        pad(bytes, &name, cells);
    }
    bytes.extend_from_slice(b" (");
    if commit.uncommitted {
        push(runs, &bytes[start..], None);
        let label = bytes.len();
        bytes.extend_from_slice(UNCOMMITTED.as_bytes());
        push(runs, &bytes[label..], Some(face));
        let rest = bytes.len();
        bytes.resize((label + author + 1 + DATE).max(bytes.len()), b' ');
        push(runs, &bytes[rest..], None);
    } else {
        pad(bytes, &escaped(&commit.author), author);
        bytes.push(b' ');
        pad(bytes, date.as_bytes(), DATE);
        push(runs, &bytes[start..], None);
    }
    let rest = bytes.len();
    let _ = write!(bytes, " {number:>digits$})");
    push(runs, &bytes[rest..], None);
}

/// Adds `bytes`, as the text decodes them, to `runs` in `face`.
fn push(runs: &mut Vec<(usize, Option<Highlight>)>, bytes: &[u8], face: Option<Highlight>) {
    let len = decoded_len(bytes);
    match runs.last_mut() {
        _ if len == 0 => {}
        Some((run, last)) if *last == face => *run += len,
        _ => runs.push((len, face)),
    }
}

/// `bytes` escaped on one line.
fn escaped(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    push_name(&mut out, bytes);
    out
}

/// The cells `bytes` take, each character as the display gives it, invalid bytes as one.
fn cells(bytes: &[u8]) -> usize {
    let text = String::from_utf8_lossy(bytes);
    let mut one = [0; 4];
    (text.chars())
        .map(|c| classify(c.encode_utf8(&mut one)).1.max(1))
        .sum()
}

/// Writes `bytes`, its characters that fit in `wide` cells, then spaces to `wide`.
fn pad(out: &mut Vec<u8>, bytes: &[u8], wide: usize) {
    let text = String::from_utf8_lossy(bytes);
    let mut taken = 0;
    let mut one = [0; 4];
    for c in text.chars() {
        let width = classify(c.encode_utf8(&mut one)).1.max(1);
        if taken + width > wide {
            break;
        }
        taken += width;
        out.extend_from_slice(c.encode_utf8(&mut one).as_bytes());
    }
    out.resize(out.len() + (wide - taken), b' ');
}

#[cfg(test)]
mod tests;
