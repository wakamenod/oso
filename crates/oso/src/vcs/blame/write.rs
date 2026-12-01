//! Writing an annotation's text (ADR 0209): each line of the file after its columns, the short
//! id, the date, the author and, when some line came from another name of the file, that name,
//! and each line in its commit's age's face, as Emacs's `vc-annotate` colours whole lines.
//!
//! Must not depend on: `app`, `dispatch`, `commands`, git or the file system; [`lay`] is a pure
//! function of what was read.
//!
//! - Line `n` of the text is line `n` of the file, so that the gutter's numbers are the file's
//!   and `RET` goes to the same line.
//! - The columns are as wide on every line: the author cut or padded to [`AUTHOR`] cells, the
//!   name to at most [`NAME`]. Names and authors are escaped on one line, so that no commit can
//!   draw a line of its own.
//! - A line no commit has says `uncommitted` across the columns, in a face of its own.
//! - What a line names, its commit and the file's name there, is the table's ([`Built`]),
//!   never the text's (step 2).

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
/// The cells an author takes.
pub(crate) const AUTHOR: usize = 12;
/// The most cells a file's name takes.
pub(crate) const NAME: usize = 24;
/// What a line no commit has says in the columns.
pub(crate) const UNCOMMITTED: &str = "uncommitted";
/// What ends the columns.
const BAR: &str = " │ ";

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
    let mut bytes = Vec::new();
    let mut runs: Vec<(usize, Option<Highlight>)> = Vec::with_capacity(blame.lines.len());
    for line in &blame.lines {
        let start = bytes.len();
        let commit = &blame.commits[line.commit];
        if columns {
            if commit.uncommitted {
                let wide = ID + 1 + DATE + 1 + AUTHOR + if renamed { 1 + name_cells } else { 0 };
                pad(&mut bytes, UNCOMMITTED.as_bytes(), wide);
            } else {
                bytes.extend_from_slice(commit.id.get(..ID).unwrap_or(&commit.id).as_bytes());
                bytes.push(b' ');
                pad(&mut bytes, dates[line.commit].as_bytes(), DATE);
                bytes.push(b' ');
                pad(&mut bytes, &escaped(&commit.author), AUTHOR);
                if renamed {
                    bytes.push(b' ');
                    pad(&mut bytes, &escaped(&blame.names[line.name]), name_cells);
                }
            }
            bytes.extend_from_slice(BAR.as_bytes());
        }
        bytes.extend_from_slice(&line.text);
        bytes.push(b'\n');
        let face = match ages[line.commit] {
            Some(age) => FACES[age.min(AGES - 1)],
            None => Highlight::GitUncommitted,
        };
        let len = decoded_len(&bytes[start..]);
        match runs.last_mut() {
            Some((run, last)) if *last == Some(face) => *run += len,
            _ => runs.push((len, Some(face))),
        }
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
