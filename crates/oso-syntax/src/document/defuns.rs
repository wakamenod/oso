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
//! - A Dockerfile's tree has no node for a stage, only its `FROM` line: where each ends is worked
//!   out from where the next starts, once all is highlighted (ADR 0349).
//! - Of two matches of one node, the earlier pattern's kind wins: in Rust, an `impl`'s
//!   function is a method.
//! - A piece the slice stops is done again; one past the match limit finds none.

use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use oso_core::syntax::Defun;
use tree_sitter::{Node, Tree};

use super::Document;
use super::highlight::{Piece, run_by_match};
use crate::language::Language;
use crate::queries::{Defined, Kind, Queries};

/// How many lines above the next stage are looked at for where a stage ends.
const MOST_ABOVE: usize = 100;

impl Document {
    /// Gives a Dockerfile's stages their ends, once all of the text is highlighted: each lasts to
    /// the last line before the next that is not blank nor in the comment just above it, as one
    /// found by its lines does (ADR 0349).
    pub(super) fn end_stages(&mut self) {
        if self.language != Language::Dockerfile {
            return;
        }
        let mut stages: Vec<Defun> = self.defuns.iter().cloned().collect();
        let nexts: Vec<Option<usize>> = stages
            .iter()
            .skip(1)
            .map(|next| Some(next.range.start))
            .chain([None])
            .collect();
        for (stage, next) in stages.iter_mut().zip(nexts) {
            stage.range.end = stage_end(&self.text, &stage.range, next);
        }
        // A copy, so that one past the bound on defuns stays past it.
        let mut ended = self.defuns.clone();
        ended.replace(0..self.text.len(), stages);
        self.stages = ended;
    }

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

/// Where the stage whose `FROM` is `from` ends, before `next`, the start of the next stage, if
/// there is one.
fn stage_end(text: &Rope, from: &Range<usize>, next: Option<usize>) -> usize {
    let first = text.offset_to_point(from.end).row;
    let mut above = match next {
        Some(next) => first..text.offset_to_point(next).row,
        None => first..text.max_point().row + 1,
    };
    let mut comment = next.is_some();
    let mut last = above.next_back().unwrap_or(first).max(first);
    for row in above.rev().take(MOST_ABOVE) {
        match first_byte(text, last) {
            None => comment = false,
            Some(b'#') if comment => {}
            Some(_) => break,
        }
        last = row;
    }
    (text.line_start(last) + text.line_len(last)).max(from.end)
}

/// The first byte of line `row` that is not blank.
fn first_byte(text: &Rope, row: usize) -> Option<u8> {
    let start = text.line_start(row);
    text.chunks_in_range(start..start + text.line_len(row))
        .flat_map(str::bytes)
        .find(|byte| !byte.is_ascii_whitespace())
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
