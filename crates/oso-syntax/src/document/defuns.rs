//! The defuns of a piece of a document's text, as its language's definitions query finds them
//! (ADR 0190, step 7), with the piece's highlights and in the same slice.
//!
//! Must not depend on: buffers, windows or faces; it reads the tree, and runs only on the worker.
//!
//! - A defun is a match's `@definition.<kind>` capture, named by its `@name`. A match that
//!   meets the piece counts, so a defun that holds the piece is found again with its extent.
//! - Of two matches of one node, the earlier pattern's kind wins: in Rust, an `impl`'s
//!   function is a method.
//! - A piece the slice stops is done again; one past the match limit finds none.

use std::ops::Range;
use std::time::Instant;

use oso_core::syntax::Defun;
use tree_sitter::Tree;

use super::Document;
use super::highlight::{Piece, run_by_match};
use crate::queries::{Defined, Kind, Queries};

impl Document {
    /// The defuns that meet `piece`, sorted for [`Defuns::replace`](oso_core::syntax::Defuns),
    /// or none for a language no query finds the defuns of; or how the piece went if the query
    /// was stopped.
    pub(super) fn find_defuns(
        &self,
        queries: &Queries,
        tree: &Tree,
        piece: Range<usize>,
        deadline: Instant,
    ) -> Result<Option<Vec<Defun>>, Piece> {
        let Some(prepared) =
            Defined::of(self.language).and_then(|defined| queries.get(Kind::Definitions(defined)))
        else {
            return Ok(None);
        };
        let mut found: Vec<(Defun, usize)> = Vec::new();
        let outcome = run_by_match(
            &prepared.query,
            tree,
            &self.text,
            piece,
            deadline,
            |pattern, captures| {
                let defun = captures.iter().find_map(|capture| {
                    let kind = (*prepared.kinds.get(capture.index as usize)?)?;
                    Some((capture.node.byte_range(), kind))
                });
                let Some((range, kind)) = defun else {
                    return;
                };
                let name = captures
                    .iter()
                    .find(|capture| Some(capture.index) == prepared.name)
                    .map(|capture| capture.node.byte_range())
                    .filter(|name| range.start <= name.start && name.end <= range.end)
                    .unwrap_or(range.start..range.start);
                found.push((Defun { range, name, kind }, pattern));
            },
        );
        match outcome {
            None => {}
            Some(Piece::Stopped) => return Err(Piece::Stopped),
            // Past the match limit: this piece's defuns are not known, so it has none.
            Some(_) => return Ok(Some(Vec::new())),
        }
        found.sort_by(|(a, first), (b, second)| {
            a.range
                .start
                .cmp(&b.range.start)
                .then(b.range.end.cmp(&a.range.end))
                .then(first.cmp(second))
        });
        Ok(Some(found.into_iter().map(|(defun, _)| defun).collect()))
    }
}

#[cfg(test)]
mod tests;
