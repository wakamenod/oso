//! Haskell's functions (ADR 0375): the grammar has a node for a signature and one for each equation,
//! side by side, and those of one name are one defun, as by their lines.
//!
//! Must not depend on: the worker; it reads the tree and the text.
//!
//! - Comments, pragmas and the preprocessor's lines may stand between them.
//! - Each node finds the whole function, so that a piece that starts in its middle gives it whole.
//! - What stands between two nodes makes them one function or two, so a piece finds the functions just
//!   before and after it too, and they take the place of what was where they are ([`reaching_out`]).
//! - The grammar may read an equation as either of two kinds, `function` or a `bind` by a pattern: both are
//!   the function's ([`called`]).
//! - At most [`MOST_EQUATIONS`] of one name are joined, before a node and after it.

use std::ops::Range;

use oso_core::rope::Rope;
use oso_core::syntax::{Defun, DefunKind};
use tree_sitter::{Node, QueryCapture, Tree, TreeCursor};

/// The most nodes passed on one side of a function's node.
const MOST_EQUATIONS: usize = 1024;

/// The signature or equation a match holds, if it is of one.
pub(super) fn declaration<'tree>(captures: &[QueryCapture<'tree>]) -> Option<Node<'tree>> {
    let node = captures.first()?.node;
    matches!(node.kind(), "signature" | "function" | "bind").then_some(node)
}

/// Where the code that `tree` was read from ends: with `text`, or in a literate file before the prose after it.
pub(super) fn code_end(text: &Rope, tree: &Tree) -> usize {
    let last = tree.included_ranges().last().map(|range| range.end_byte);
    last.map_or(text.len(), |end| end.min(text.len()))
}

/// The function that `node`, a signature or an equation, is of; none for one in a `let`, a `where`
/// or a statement, and for one that names nothing, as `(a, b) = c`.
/// The code ends at `code_end`.
pub(super) fn function(text: &Rope, code_end: usize, node: Node) -> Option<Defun> {
    let kind = match node.parent()?.kind() {
        "declarations" => DefunKind::Function,
        "class_declarations" | "instance_declarations" => DefunKind::Method,
        _ => return None,
    };
    let name = name(node)?;
    let same = |other: Node| {
        self::name(other).is_some_and(|other| {
            other.len() == name.len() && bytes(text, other).eq(bytes(text, name.clone()))
        })
    };
    let mut cursor = node.parent()?.walk();
    cursor.goto_first_child_for_byte(node.start_byte());
    while cursor.node() != node {
        if !cursor.goto_next_sibling() {
            return None;
        }
    }
    let first = furthest(cursor.clone(), true, same);
    let last = furthest(cursor, false, same);
    Some(Defun {
        range: first.start_byte()..end_of(text, code_end, last),
        name: self::name(first).unwrap_or(name),
        kind,
    })
}

/// Where `node`, a definition, ends. If the code, up to `code_end`, ends with it and with a `{-` comment, it
/// ends with the last thing before that which is no comment and not empty: the grammar takes such a comment
/// for a part of the block before it or not, by whether a line break ends the text, and an edit can leave
/// either.
pub(super) fn end_of(text: &Rope, code_end: usize, node: Node) -> usize {
    if node.end_byte() < code_end {
        return node.end_byte();
    }
    let mut cursor = node.walk();
    let mut in_comment = false;
    for _ in 0..MOST_EQUATIONS {
        let at = cursor.node();
        let is_empty = at.start_byte() == at.end_byte();
        if at.is_extra() && !is_empty && !in_comment {
            let start = at.start_byte();
            in_comment =
                at.kind() != "pragma" && bytes(text, start..at.end_byte()).take(2).eq(*b"{-");
            if !in_comment {
                break;
            }
        }
        if at.is_extra() || is_empty {
            if !cursor.goto_previous_sibling() {
                break;
            }
        } else if !cursor.goto_last_child() {
            return at.end_byte();
        }
    }
    node.end_byte()
}

/// The functions next to `piece` in the tree of `root`, before it and after it, in each list of
/// declarations that holds the piece's end on that side. Where a declaration holds that end, they are
/// the ones next to it: an edit within it may have parted it from them, or them from each other.
/// A piece may start past the end of all declarations, as the prose after a literate file's last code
/// does: the last function may have reached into it before the edit.
pub(super) fn beside(text: &Rope, code_end: usize, root: Node, piece: &Range<usize>) -> Vec<Defun> {
    let mut found = Vec::new();
    for (at, before) in [(piece.start, true), (piece.end, false)] {
        let mut within = root;
        loop {
            let next = within.first_child_for_byte(at);
            let holds = next.filter(|next| next.start_byte() < at);
            let previous = || match next {
                Some(next) => next.prev_sibling(),
                None => within.child(within.child_count().saturating_sub(1)),
            };
            if is_list(within) {
                let beside = if before {
                    previous()
                } else if let Some(holds) = holds {
                    holds.next_sibling()
                } else {
                    next
                };
                found.extend(
                    std::iter::successors(beside, |node| sibling(*node, before))
                        .take(MOST_EQUATIONS)
                        .find(|node| node.is_named() && !node.is_extra())
                        .and_then(|node| function(text, code_end, node)),
                );
            }
            let ended = || {
                std::iter::successors(previous(), |node| sibling(*node, true))
                    .take(MOST_EQUATIONS)
                    .find(|node| !node.is_extra())
                    .filter(|node| is_list(*node))
            };
            let Some(inner) = holds.or_else(|| before.then(ended).flatten()) else {
                break;
            };
            within = inner;
        }
    }
    found
}

/// Where the functions of `found`, the defuns of `piece`, are that it does not hold whole: `found` takes
/// the place of what was there too. What stands between one and the piece stays, as a class's other
/// methods do before the function after it. Of another definition that starts before the piece it is the
/// first byte alone: it may have ended before the piece until now, and what is in it stays.
pub(super) fn reaching_out(
    piece: &Range<usize>,
    found: &[Defun],
) -> impl Iterator<Item = Range<usize>> {
    found
        .iter()
        .filter(|defun| defun.range.start < piece.start || piece.end < defun.range.end)
        .filter_map(|defun| match defun.kind {
            DefunKind::Function | DefunKind::Method => Some(defun.range.clone()),
            DefunKind::Interface | DefunKind::Implementation | DefunKind::Type
                if defun.range.start < piece.start =>
            {
                Some(defun.range.start..defun.range.start + 1)
            }
            _ => None,
        })
}

/// The node before `node`, or the one after it.
fn sibling(node: Node<'_>, before: bool) -> Option<Node<'_>> {
    if before {
        node.prev_sibling()
    } else {
        node.next_sibling()
    }
}

/// Whether `node` holds declarations side by side.
fn is_list(node: Node) -> bool {
    matches!(
        node.kind(),
        "declarations" | "class_declarations" | "instance_declarations"
    )
}

/// The last node from the one at `cursor` on, before it or after it, that is `same`, with nothing
/// else between. A cursor takes a step in the same time in a list of any length.
fn furthest<'tree>(
    mut cursor: TreeCursor<'tree>,
    before: bool,
    same: impl Fn(Node) -> bool,
) -> Node<'tree> {
    let mut kept = cursor.node();
    for _ in 0..MOST_EQUATIONS {
        let stepped = if before {
            cursor.goto_previous_sibling()
        } else {
            cursor.goto_next_sibling()
        };
        if !stepped {
            break;
        }
        let next = cursor.node();
        if !next.is_named() || next.is_extra() {
            continue;
        }
        if !same(next) {
            break;
        }
        kept = next;
    }
    kept
}

/// What a signature or an equation names: the first of a signature's names, and an operator without
/// its brackets or a function without its backticks.
fn name(node: Node) -> Option<Range<usize>> {
    if !matches!(node.kind(), "signature" | "function" | "bind") {
        return None;
    }
    let named = (node.child_by_field_name("name")).or_else(|| node.child_by_field_name("names"));
    let named = match named {
        Some(named) if named.kind() == "binding_list" => named.named_child(0)?,
        Some(named) => named,
        None if let Some(called) = called(node) => called,
        // `a <+> b = c`, and `(a <+> b) c = d`.
        None => {
            let mut head = node.named_child(0)?;
            for _ in 0..4 {
                if head.kind() == "infix" {
                    break;
                }
                head = head.named_child(0)?;
            }
            head.child_by_field_name("operator")?
        }
    };
    match named.kind() {
        "prefix_id" | "infix_id" => named.named_child(0).map(|inner| inner.byte_range()),
        _ => Some(named.byte_range()),
    }
}

/// The function that `bind`, `f 0 = a` read as a value bound by the pattern `f 0`, is of: the grammar may read an
/// equation so too. In a pattern that is one, a constructor stands first.
fn called(bind: Node<'_>) -> Option<Node<'_>> {
    let mut called = bind.child_by_field_name("pattern")?;
    if called.kind() != "apply" {
        return None;
    }
    for _ in 0..MOST_EQUATIONS {
        if called.kind() != "apply" {
            break;
        }
        called = called.child_by_field_name("function")?;
    }
    (called.kind() == "variable").then_some(called)
}

/// The text's bytes in `range`.
fn bytes(text: &Rope, range: Range<usize>) -> impl Iterator<Item = u8> {
    text.chunks_in_range(range).flat_map(str::bytes)
}
