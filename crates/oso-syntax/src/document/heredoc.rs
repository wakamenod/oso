//! PHP's heredocs and nowdocs named for a language, as `<<<SQL`: which of them another grammar
//! parses (ADR 0366); [`super::nested`] parses and paints them, as it does Markdown's fenced code.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and PHP's tree, and runs only on
//! the worker.
//!
//! - The name is one of a few, in any ASCII case. Others say what a text is for, and a short one
//!   such as `C` is no language's.
//! - The variables and expressions in a heredoc keep PHP's colours, and are left out of the text
//!   the other grammar reads.
//! - The text is no string where another grammar reads it: what that leaves plain is plain.
//! - One longer than a fence may be stays a string throughout.
//! - Children are walked with a `TreeCursor`, never by recursion.

use oso_core::rope::Rope;
use tree_sitter::Node;

use super::nested::{Found, NestedText, included, short_text};
use crate::language::Language;
use crate::paint::Capture;

/// The longest heredoc highlighted with its language, in bytes: a fence's limit.
const MAX_HEREDOC_BYTES: usize = super::fence::MAX_FENCE_BYTES;

/// The longest name read: longer ones name no language here.
const MAX_NAME_BYTES: usize = 10;

/// What another grammar parses of `node`, a heredoc or a nowdoc PHP's injection query found.
pub(super) fn found<'tree>(text: &Rope, node: Node<'tree>) -> Found<'tree> {
    if node.byte_range().len() > MAX_HEREDOC_BYTES {
        return Found::Skip;
    }
    let language = (node.child_by_field_name("identifier")).and_then(|name| named(text, name));
    let (Some(language), Some(body)) = (language, node.child_by_field_name("value")) else {
        return Found::Skip;
    };
    let (mut ranges, mut kept) = (Vec::new(), Vec::new());
    let mut from = body.start_byte();
    let mut cursor = body.walk();
    let mut more = cursor.goto_first_child();
    while more {
        let child = cursor.node();
        if !matches!(
            child.kind(),
            "string_content" | "nowdoc_string" | "escape_sequence"
        ) {
            ranges.extend(included(text, from..child.start_byte()));
            from = child.end_byte();
            kept.push(child.byte_range());
        }
        more = cursor.goto_next_sibling();
    }
    ranges.extend(included(text, from..body.end_byte()));
    Found::Within((ranges, language), kept, node.byte_range())
}

/// Takes the colours of a string from `captures`, the host's, where `code` is read by another grammar,
/// if the host is PHP, or a script with GraphQL in it: they would show under what that grammar leaves plain.
pub(super) fn uncover(host: Language, code: &[NestedText], captures: &mut Vec<Capture>) {
    let strings = matches!(
        host,
        Language::Php | Language::JavaScript | Language::TypeScript | Language::Tsx
    );
    if !strings || code.is_empty() {
        return;
    }
    // In order, and none overlaps another.
    let ranges: Vec<_> = code.iter().flat_map(|(ranges, _)| ranges).collect();
    captures.retain(|capture| {
        let next = ranges.partition_point(|range| range.end_byte < capture.range.end);
        (ranges.get(next)).is_none_or(|range| capture.range.start < range.start_byte)
    });
}

/// The language `name`, a heredoc's, is.
fn named(text: &Rope, name: Node) -> Option<Language> {
    let mut read = [0; MAX_NAME_BYTES];
    let name = short_text(text, name.byte_range(), &mut read)?;
    name.make_ascii_lowercase();
    match &*name {
        b"sql" => Some(Language::Sql),
        b"html" => Some(Language::Html),
        b"json" => Some(Language::Json),
        b"css" => Some(Language::Css),
        b"js" | b"javascript" => Some(Language::JavaScript),
        b"xml" => Some(Language::Xml),
        _ => None,
    }
}
