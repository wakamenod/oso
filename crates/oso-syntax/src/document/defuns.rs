//! The defuns of a piece of a document's text, as its language's definitions query finds them
//! (ADR 0190, step 7), with the piece's highlights and in the same slice.
//!
//! Must not depend on: buffers, windows or faces; it reads the tree, and runs only on the worker.
//!
//! - A defun is a match's `@definition.<kind>` capture, named by its `@name`, or from the first
//!   to the last of several, as Dart's `Point.origin`. A match that meets the piece counts, so a
//!   defun that holds the piece is found again with its extent.
//! - Dart's grammar puts a definition's annotations in its node, and Swift's its attributes: the
//!   defun starts after them, on the line its head is on, as one found by its line does (ADR 0343,
//!   ADR 0346).
//! - Of two matches of one node, the earlier pattern's kind wins: in Rust, an `impl`'s
//!   function is a method.
//! - A piece the slice stops is done again; one past the match limit finds none.

use std::ops::Range;
use std::time::Instant;

use oso_core::syntax::Defun;
use tree_sitter::{Node, Tree};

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
                    let node = capture.node;
                    Some((after_annotations(node)..node.end_byte(), kind))
                });
                let Some((range, kind)) = defun else {
                    return;
                };
                let name = captures
                    .iter()
                    .filter(|capture| Some(capture.index) == prepared.name)
                    .map(|capture| capture.node.byte_range())
                    .reduce(|first, last| first.start..last.end)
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

/// Where `node` starts past the annotations or attributes it starts with, and the comments after
/// them. Swift's are the first of its `modifiers`.
fn after_annotations(node: Node) -> usize {
    let mut cursor = node.walk();
    if !cursor.goto_first_child() {
        return node.start_byte();
    }
    let swift = cursor.node().kind() == "modifiers";
    if swift {
        cursor.goto_first_child();
    }
    if !is_annotation(cursor.node()) {
        return node.start_byte();
    }
    loop {
        while cursor.goto_next_sibling() {
            let child = cursor.node();
            if !is_annotation(child) && !child.is_extra() {
                return child.start_byte();
            }
        }
        // Swift's modifiers are attributes alone: past them, in the definition.
        if !swift || !cursor.goto_parent() || cursor.node() == node {
            return node.start_byte();
        }
    }
}

/// Whether `node` is one of Dart's annotations or of Swift's attributes.
fn is_annotation(node: Node) -> bool {
    matches!(node.kind(), "annotation" | "attribute")
}

#[cfg(test)]
mod tests;
