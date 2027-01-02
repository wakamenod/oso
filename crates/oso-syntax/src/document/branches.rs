//! C#'s branches of an `#if` after the first (ADR 0390): its grammar reads all from the `#else` or `#elif` to the
//! `#endif` as one token. What they hold is read once more, by the same grammar; [`super::nested`] paints it.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and the tree, and runs only on the worker.
//!
//! - Which branch is compiled, oso does not know. So all have colours.
//! - The branches are read one after another as one text, with no class around them: what stands only in one, as a property,
//!   has the colours that its words have by themselves. What they leave open ends with them.
//! - Branches within a branch stay plain but for the first, as they are one token again.
//! - Most files have none, so the query runs only where a line starts with such a word ([`may_be_in`]).
//! - All of them together longer than a fence may be stay plain.

use std::ops::Range;

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight;
use tree_sitter::Node;

use super::nested::{Found, included};
use crate::language::Language;
use crate::paint::Capture;

/// The longest text highlighted so, in bytes: a fence's limit.
const MAX_BYTES: usize = super::fence::MAX_FENCE_BYTES;

/// A line that is a directive of an `#if`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Directive {
    If,
    /// `#else`, or `#elif` with its condition.
    Branch,
    EndIf,
}

/// The directive that `line` is, if it is one of an `#if`, and its `#` with its word, from the line's start.
fn directive(line: &str) -> Option<(Directive, Range<usize>)> {
    let rest = line.trim_start().strip_prefix('#')?.trim_start();
    let len = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let which = match &rest[..len] {
        "if" => Directive::If,
        "else" | "elif" => Directive::Branch,
        "endif" => Directive::EndIf,
        _ => return None,
    };
    let word = line.len() - rest.len();
    Some((which, line.len() - line.trim_start().len()..word + len))
}

fn text_of(text: &Rope, range: Range<usize>) -> String {
    text.chunks_in_range(range).collect()
}

/// Whether such a branch may meet `piece`: one starts in it or before it.
pub(super) fn may_be_in(text: &Rope, piece: &Range<usize>) -> bool {
    let from = text.clip_offset(piece.start.saturating_sub(MAX_BYTES), Bias::Left);
    let near = text_of(text, from..piece.end);
    // Few files have the words at all.
    (near.contains("else") || near.contains("elif"))
        && (near.lines()).any(|line| matches!(directive(line), Some((Directive::Branch, _))))
}

/// Each branch's directive line in the token at `whole`, those of an `#if` within a branch left out.
fn branches(text: &Rope, whole: &Range<usize>) -> Vec<Range<usize>> {
    let read = text_of(text, whole.clone());
    let (mut deep, mut at, mut found) = (0_usize, whole.start, Vec::new());
    for line in read.split_inclusive('\n') {
        let range = at..at + line.len();
        at = range.end;
        match directive(line) {
            Some((Directive::If, _)) => deep += 1,
            Some((Directive::EndIf, _)) => deep = deep.saturating_sub(1),
            Some((Directive::Branch, _)) if deep == 0 => found.push(range),
            _ => {}
        }
    }
    found
}

/// What C#'s grammar reads again of `node`, the branches after the first.
pub(super) fn found<'tree>(text: &Rope, node: Node<'tree>) -> Found<'tree> {
    let whole = node.byte_range();
    if whole.len() > MAX_BYTES {
        return Found::Skip;
    }
    let lines = branches(text, &whole);
    let ends = (lines.iter().skip(1).map(|line| line.start)).chain([whole.end]);
    let code = (lines.iter().zip(ends)).flat_map(|(line, end)| included(text, line.end..end));
    Found::Within((code.collect(), Language::CSharp), Vec::new(), whole)
}

/// Adds the colours of the branches' own directives in `blocks`, the tokens found, as those of an `#if` have them.
pub(super) fn paint_directives(text: &Rope, blocks: &[Range<usize>], captures: &mut Vec<Capture>) {
    for line in blocks.iter().flat_map(|block| branches(text, block)) {
        let read = text_of(text, line.clone());
        let Some((_, word)) = directive(&read) else {
            continue;
        };
        let mut add = |range: Range<usize>, class| {
            captures.push(Capture {
                range: line.start + range.start..line.start + range.end,
                layer: 0,
                pattern: 0,
                class: Some(class),
            });
        };
        let mut at = word.end;
        add(word, Highlight::Macro);
        // The names of an `#elif`'s condition, up to a comment.
        let end = read.find("//").unwrap_or(read.len()).max(at);
        for part in read[at..end].split_inclusive(|c: char| c != '_' && !c.is_alphanumeric()) {
            let name = part.trim_end_matches(|c: char| c != '_' && !c.is_alphanumeric());
            if !name.is_empty() {
                add(at..at + name.len(), Highlight::Constant);
            }
            at += part.len();
        }
        if end < read.trim_end().len() {
            add(end..read.trim_end().len(), Highlight::Comment);
        }
    }
}

#[cfg(test)]
mod tests;
