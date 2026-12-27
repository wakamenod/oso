//! Queries that list every line, as a buffer's line search does with nothing typed (ADR 0154).
//!
//! Must not depend on: the editor's state, threads or I/O.

use std::ops::Range;

use super::{LineHit, LineQuery, newlines};

impl LineQuery {
    /// Whether it lists every line that holds no excluded component, as it has no other: a
    /// buffer's line search with no input, or only `!` ones, lists its lines (ADR 0154).
    pub(crate) fn lists_every_line(&self) -> bool {
        !self.too_long && self.components.iter().all(|component| component.not)
    }

    /// As [`LineQuery::matches_line`], but a query that lists every line
    /// ([`LineQuery::lists_every_line`]) matches a line that is not empty and holds no excluded
    /// component, at its start.
    pub(crate) fn matches_listed(&self, line: &[u8]) -> Option<Range<usize>> {
        if !self.lists_every_line() {
            return self.matches_line(line);
        }
        let excluded = self
            .components
            .iter()
            .any(|component| component.regex.is_match(line));
        (!line.is_empty() && !excluded).then_some(0..0)
    }

    /// As [`LineQuery::find_in_block`], but a query that lists every line finds each one
    /// [`LineQuery::matches_listed`] matches.
    pub fn find_listed_in_block(&self, block: &[u8], mut hit: impl FnMut(LineHit)) -> usize {
        if !self.lists_every_line() {
            return self.find_in_block(block, hit);
        }
        let body = block.strip_suffix(b"\n").unwrap_or(block);
        let mut at = 0;
        for (line, bytes) in body.split(|&byte| byte == b'\n').enumerate() {
            let text = bytes.strip_suffix(b"\r").unwrap_or(bytes);
            if let Some(first) = self.matches_listed(text) {
                hit(LineHit {
                    line,
                    range: at..at + text.len(),
                    first,
                });
            }
            at += bytes.len() + 1;
        }
        newlines(block)
    }
}
