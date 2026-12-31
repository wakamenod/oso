//! The places that TypeScript's compiler names where it does not write to a terminal (ADR 0361):
//! `src/a.ts(3,5): error TS2322: …`. On a terminal its form is that of the general rule.
//!
//! Must not depend on: the editor, the file system or threads; these are rules over text.
//!
//! - The path is all that is before the numbers, so it may hold blanks, brackets and parentheses, as
//!   `app/(shop)/[id]/page.tsx` does.
//! - The code begins with `TS`. TypeScript 7 puts another name there for an error that is not its own.
//! - A tool that runs the compiler for several packages puts a name before each line, `web: `, which is no part of the path.

use std::ops::Range;
use std::sync::Arc;

use oso_core::editor::RunText;
use regex::Regex;

use super::trace::Of;
use super::{Reader, severity};

const ERROR: &str = concat!(
    r"^(\S.*?)\(([0-9]{1,7}),([0-9]{1,7})\): ",
    r"(error|warning|message|suggestion) [A-Za-z][A-Za-z_-]*[0-9]{1,6}: ",
);

pub(super) fn pattern() -> Option<Regex> {
    Regex::new(ERROR).ok()
}

impl Reader {
    /// Adds the place that `line` names if TypeScript's compiler wrote it, and says whether it did.
    pub(super) fn typescript_s(
        &mut self,
        line: &str,
        of: Of,
        start: usize,
        out: &mut RunText,
    ) -> bool {
        // Most lines have none.
        if !line.contains("): ") {
            return false;
        }
        let patterns = Arc::clone(&self.patterns);
        let found = (patterns.typescript.as_ref()).and_then(|form| form.captures(line));
        let Some([path, row, column, word]) = found
            .and_then(|found| Some([found.get(1)?, found.get(2)?, found.get(3)?, found.get(4)?]))
        else {
            return false;
        };
        let from = path.as_str().rfind(": ").map_or(0, |at| at + 2);
        let number = |of: regex::Match<'_>| of.as_str().parse().ok().filter(|of: &usize| *of > 0);
        let Some(row) = number(row) else {
            return false;
        };
        let bad = severity(word.as_str());
        let at: Range<usize> = start + from..start + column.end() + 1;
        let named = path.as_str()[from..].to_owned();
        self.put(named, at, (row, number(column)), (bad, of), out);
        self.word(word.range(), bad, start, out);
        true
    }
}

#[cfg(test)]
mod tests;
