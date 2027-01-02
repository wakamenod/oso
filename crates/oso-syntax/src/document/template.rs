//! JavaScript's and TypeScript's template strings in GraphQL (ADR 0388): what of them GraphQL's reader reads;
//! [`super::nested`] paints it, as it does PHP's heredocs ([`super::heredoc`]).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and a script's tree, and runs only on
//! the worker.
//!
//! - Most scripts hold none, and the query costs each piece about a seventh more. So it runs only where one of a few words
//!   stands in the piece, or so near before it that such a string may reach into it ([`may_be_in`]).
//! - Which ones are in GraphQL, the query says: `` gql`…` ``, `` graphql(`…`) `` and `` /* GraphQL */ `…` ``.
//! - What a `${…}` holds keeps the script's colours, and is left out of what is read. Most often it is a fragment, after
//!   the definitions.
//! - The text is no string then: what GraphQL leaves plain is plain. The backquotes stay a string's.
//! - One longer than a fence may be stays a string throughout.
//! - In a Vue component's scripts they are found in the scripts' trees and painted over what those give ([`in_scripts`],
//!   ADR 0367), as its parts are painted beside each other.
//! - Children are walked with a `TreeCursor`, never by recursion.

use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use tree_sitter::Node;

use super::Document;
use super::highlight::Piece;
use super::nested::{Found, NestedText, included, widen};
use super::parts::{Painted, Trees, between, clip, filled, meeting};
use crate::language::Language;
use crate::paint::paint;
use crate::queries::{Host, Kind, Queries};

/// The longest text highlighted so, in bytes: a fence's limit.
const MAX_BYTES: usize = super::fence::MAX_FENCE_BYTES;

/// The words that tell of GraphQL.
const WORDS: [&str; 3] = ["gql", "graphql", "GraphQL"];

/// How far before its string a tag may start: blanks, a type or a comment may come between them.
const MOST_BEFORE: usize = 256;

/// Whether a template string in GraphQL may meet `piece`: one of the words that tell one stands in it or before it.
pub(super) fn may_be_in(text: &Rope, piece: &Range<usize>) -> bool {
    let near = near(text, MAX_BYTES + MOST_BEFORE, piece).1;
    WORDS.iter().any(|word| near.contains(word))
}

/// The text of `range` and of up to `before` bytes before it, and where that starts.
fn near(text: &Rope, before: usize, range: &Range<usize>) -> (usize, String) {
    let from = text.clip_offset(range.start.saturating_sub(before), Bias::Left);
    (from, text.chunks_in_range(from..range.end).collect())
}

/// Where the tag of a string that starts at `start` starts: the last of the words that tell of GraphQL before it, or the
/// `/*` before that.
fn tag_of(text: &Rope, start: usize) -> Option<usize> {
    let (from, near) = near(text, MOST_BEFORE, &(start..start));
    let at = WORDS.iter().filter_map(|word| near.rfind(word)).max()?;
    let comment = near[..at].trim_end().strip_suffix("/*");
    Some(from + comment.map_or(at, str::len))
}

/// What GraphQL's reader reads of `node`, a template string that the query of a script found; the query's other captures
/// are what told it.
pub(super) fn found<'tree>(text: &Rope, node: Node<'tree>) -> Found<'tree> {
    let whole = node.byte_range();
    if node.kind() != "template_string" || whole.len() > MAX_BYTES || whole.len() < 2 {
        return Found::Skip;
    }
    // A tag further off would be missed by a piece that starts late in the string.
    let Some(tag) = tag_of(text, whole.start) else {
        return Found::Skip;
    };
    let (mut ranges, mut kept) = (Vec::new(), Vec::new());
    let (mut from, end) = (whole.start + 1, whole.end - 1);
    let mut cursor = node.walk();
    let mut more = cursor.goto_first_child();
    while more {
        let child = cursor.node();
        if child.kind() == "template_substitution" {
            ranges.extend(included(text, from..child.start_byte().max(from)));
            from = child.end_byte();
            kept.push(child.byte_range());
        }
        more = cursor.goto_next_sibling();
    }
    ranges.extend(included(text, from..end.max(from)));
    // From its tag on, so that an edit there, maybe lines above, has the whole painted again.
    Found::Within((ranges, Language::Graphql), kept, tag..whole.end)
}

/// The template strings in GraphQL of a component's scripts that a piece meets, in order: what is read of each, and the
/// whole it is painted with.
#[derive(Default)]
pub(super) struct InScripts {
    texts: Vec<NestedText>,
    pub(super) blocks: Vec<Range<usize>>,
}

impl Document {
    /// Those of the scripts in `trees` that `piece` meets, and `piece` with the whole of each.
    pub(super) fn in_scripts(
        &mut self,
        queries: &mut Queries,
        trees: &Trees,
        piece: Range<usize>,
        deadline: Instant,
    ) -> Result<(Range<usize>, InScripts), Piece> {
        let mut found = Vec::new();
        for language in [Language::JavaScript, Language::TypeScript, Language::Tsx] {
            let scripts = trees.ranges(language);
            let (Some(tree), Some(host)) = (trees.tree(language), Host::of(language)) else {
                continue;
            };
            if meeting(scripts, &piece).is_empty() || !may_be_in(&self.text, &piece) {
                continue;
            }
            let kind = Kind::Injections(host);
            if !queries.tried(kind) {
                queries.prepare(kind);
                return Err(Piece::Compiled);
            }
            let at = (host, piece.clone(), &mut self.slow);
            let nested = match widen(&self.text, queries, tree, at, deadline) {
                Ok((_, nested)) => nested,
                // Past the match limit: they stay strings.
                Err(Piece::Limit) => continue,
                Err(outcome) => return Err(outcome),
            };
            // The scripts in a language are one tree, and an unclosed string goes on into the next one.
            let uncut = |block: &Range<usize>| {
                let next = scripts.partition_point(|script| script.end < block.end);
                (scripts.get(next)).is_some_and(|script| script.start <= block.start)
            };
            found.extend(
                (nested.blocks.into_iter().zip(nested.code)).filter(|(block, _)| uncut(block)),
            );
        }
        found.sort_unstable_by_key(|(block, _)| block.start);
        let start = found.first().map_or(piece.start, |(block, _)| block.start);
        let end = found.last().map_or(piece.end, |(block, _)| block.end);
        let (blocks, texts) = found.into_iter().unzip();
        let whole = piece.start.min(start)..piece.end.max(end);
        Ok((whole, InScripts { texts, blocks }))
    }

    /// Paints `found`, which `piece` holds whole, in place of the string's colours that `painted` has there.
    pub(super) fn paint_in_scripts(
        &mut self,
        queries: &Queries,
        found: InScripts,
        piece: &Range<usize>,
        deadline: Instant,
        painted: &mut Painted,
    ) -> Option<Piece> {
        if found.texts.is_empty() {
            return None;
        }
        let ranges: Vec<_> = (found.texts.iter().flat_map(|(ranges, _)| ranges))
            .map(|range| range.start_byte..range.end_byte)
            .collect();
        let mut captures = Vec::new();
        let texts = (found.texts, &[][..]);
        let at = (piece.clone(), 0);
        let outcome = self.highlight_nested(queries, texts, at, deadline, &mut captures);
        if outcome.is_some() {
            return outcome;
        }
        let scripts = filled(piece, std::mem::take(painted));
        clip(scripts, piece.start, &between(&ranges, piece), painted);
        let runs = paint(&self.text, piece.clone(), captures);
        clip(runs, piece.start, &ranges, painted);
        None
    }
}

#[cfg(test)]
mod tests;
