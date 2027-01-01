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
//! - Children are walked with a `TreeCursor`, never by recursion.

use std::ops::Range;

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use tree_sitter::Node;

use super::nested::{Found, included};
use crate::language::Language;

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

#[cfg(test)]
mod tests;
