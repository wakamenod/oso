//! Whether the program was made from the texts kept at its build (ADR 0371): a command that passed may
//! have been a linter's, which leaves the program of an older text.
//!
//! Must not depend on: the editor's state or the file system; the caller looks at the files.
//!
//! - Never told by which of two files is newer: a copy or an archive can set a time back.
//! - A command that writes the program without compiling it, as one that only signs it, counts as
//!   having made it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use oso_core::buffer::FileStamp;

use super::program::Program;

/// The most programs known.
const MAX_KNOWN: usize = 64;

/// The source files with breakpoints, each as it was on disk: `None` for one that could not be read.
pub(super) type Sources = HashMap<PathBuf, Option<FileStamp>>;

/// The programs known to be made from sources as they were then, the oldest first.
#[derive(Default)]
pub(super) struct Known(Vec<(Program, Sources)>);

impl Known {
    /// Keeps that `program` was made from `sources`, in place of what was known of its path: a build
    /// wrote it, or the person said so.
    pub(super) fn keep(&mut self, program: Program, sources: Sources) {
        self.forget(&program.path);
        if self.0.len() == MAX_KNOWN {
            self.0.remove(0);
        }
        self.0.push((program, sources));
    }

    /// Lets go of what is known of the program at `path`.
    pub(super) fn forget(&mut self, path: &Path) {
        self.0.retain(|(known, _)| known.path != path);
    }

    /// Whether `now`, the program after a command that passed, is made from `sources`, as they are on
    /// disk now. `before` is the program before that command, `None` if there was none, or `Err` if no
    /// command ran.
    pub(super) fn is_made(
        &self,
        before: Result<Option<&Program>, NoBuild>,
        now: &Program,
        sources: &Sources,
    ) -> bool {
        let wrote = before.is_ok_and(|before| before.is_none_or(|before| !same_file(before, now)));
        wrote
            || (self.0.iter())
                .any(|(known, then)| same_file(known, now) && are_as_then(sources, then))
    }

    /// Whether `now`, which cargo says it did not compile, is a known program made from `sources`, as they
    /// are on disk now. Cargo puts a copy in its place at each build, with the time and the size of what it
    /// copied, so the file's identity does not count here.
    pub(super) fn is_known_copy(&self, now: &Program, sources: &Sources) -> bool {
        (self.0.iter()).any(|(known, then)| {
            known.path == now.path
                && known.stamp.same_content(now.stamp)
                && are_as_then(sources, then)
        })
    }
}

/// The person gave no build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NoBuild;

/// Whether the two looks found one file, not written between them.
fn same_file(one: &Program, other: &Program) -> bool {
    one.path == other.path && same(one.stamp, other.stamp)
}

/// By time, size and identity. The mode does not count: `chmod` builds nothing.
fn same(one: FileStamp, other: FileStamp) -> bool {
    one.same_content(other) && one.identity == other.identity
}

/// Whether each of `sources`, as they are now, is among `then`, and as it was.
fn are_as_then(sources: &Sources, then: &Sources) -> bool {
    (sources.iter()).all(|(path, now)| is_as_then(then, path, *now))
}

/// Whether the source `path`, `now` on disk, is among `then`, and as it was.
fn is_as_then(then: &Sources, path: &Path, now: Option<FileStamp>) -> bool {
    let then = then.get(path).copied().flatten();
    then.zip(now).is_some_and(|(then, now)| same(then, now))
}

#[cfg(test)]
mod tests;
