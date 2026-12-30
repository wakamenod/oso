//! OCaml's items (ADR 0378): those of a structure, a signature or an object, each `and` one of its own.
//!
//! Must not depend on: the worker; it reads the tree.
//!
//! - The grammar has one node for `let a = b and c = d`, and in it one for each binding, without the
//!   `let` or the `and` before it. A binding's defun starts at that word.
//! - What `let … in` defines is a part of an expression, and none. The node around it says so.
//! - No query finds them: from its match, the word before a binding and the node around it are found by
//!   steps from the root, and nested items would take time by the square of their depth. One walk goes
//!   down the piece instead.

use std::ops::Range;
use std::time::Instant;

use oso_core::syntax::{Defun, DefunKind};
use tree_sitter::{Node, Tree, TreeCursor};

/// The clock is read once in so many nodes.
const NODES_A_LOOK: u32 = 256;

/// The most parts of a binding read for whether it is a function: its parameters come first.
const MOST_PARTS: usize = 32;

/// The items of `tree` that meet `piece`, in the order they start, or `None` past `deadline`.
pub(super) fn find(tree: &Tree, piece: &Range<usize>, deadline: Instant) -> Option<Vec<Defun>> {
    let mut found = Vec::new();
    let mut cursor = tree.walk();
    let mut nodes = 0u32;
    // For each node around the one at the cursor: whether it is a `let … in`'s.
    let mut around = Vec::new();
    loop {
        nodes += 1;
        if nodes.is_multiple_of(NODES_A_LOOK) && Instant::now() >= deadline {
            return None;
        }
        let node = cursor.node();
        let local = around.last().copied().unwrap_or(false);
        if !local {
            if holds_bindings(node.kind()) {
                bindings(cursor.clone(), piece, &mut found);
            } else {
                found.extend(item(node).filter(|defun| meets(&defun.range, piece)));
            }
        }
        // The first child that ends past the piece's start: those before it are passed over at once.
        if node.start_byte() < piece.end
            && node.end_byte() > piece.start
            && cursor
                .goto_first_child_for_byte(piece.start.max(node.start_byte()))
                .is_some()
        {
            around.push(is_local(node.kind()));
            continue;
        }
        loop {
            if cursor.goto_next_sibling() && cursor.node().start_byte() < piece.end {
                break;
            }
            if !cursor.goto_parent() {
                found.sort_by_key(|defun| (defun.range.start, usize::MAX - defun.range.end));
                return Some(found);
            }
            around.pop();
        }
    }
}

fn meets(range: &Range<usize>, piece: &Range<usize>) -> bool {
    range.start < piece.end && piece.start < range.end
}

/// Whether a node of `kind` holds what a `let` defines for the expression after its `in`.
fn is_local(kind: &str) -> bool {
    matches!(kind, "let_expression" | "let_class_expression")
}

/// Whether a node of `kind` holds one binding, or some with `and` between them.
fn holds_bindings(kind: &str) -> bool {
    matches!(
        kind,
        "value_definition"
            | "type_definition"
            | "module_definition"
            | "class_definition"
            | "class_type_definition"
    )
}

/// The bindings that meet `piece` in the node at `cursor`, each from the word it starts with.
fn bindings(mut cursor: TreeCursor, piece: &Range<usize>, found: &mut Vec<Defun>) {
    let mut start = cursor.node().start_byte();
    if cursor
        .goto_first_child_for_byte(piece.start.max(start))
        .is_none()
    {
        return;
    }
    // The piece may start past the word its first binding starts with.
    let mut before = cursor.clone();
    while before.goto_previous_sibling() {
        if is_and(before.node()) {
            start = before.node().start_byte();
            break;
        }
        if binding(before.node()).is_some() {
            break;
        }
    }
    loop {
        let node = cursor.node();
        if is_and(node) {
            start = node.start_byte();
        }
        if start >= piece.end {
            return;
        }
        if let Some((kind, name)) = binding(node) {
            let range = start..node.end_byte();
            if meets(&range, piece) {
                found.push(Defun { range, name, kind });
            }
            // What follows starts past it, at its own `and`.
            start = node.end_byte();
        }
        if !cursor.goto_next_sibling() {
            return;
        }
    }
}

/// Whether `node` is the word before a binding after the first: `and`, or `and*` and its kin.
fn is_and(node: Node) -> bool {
    matches!(node.kind(), "and" | "let_and_operator")
}

/// What `node` binds, and its name: a pattern as it is written, as in `let () = …`.
fn binding(node: Node) -> Option<(DefunKind, Range<usize>)> {
    let (kind, name) = match node.kind() {
        "let_binding" => (
            if is_function(node) {
                DefunKind::Function
            } else {
                DefunKind::Constant
            },
            node.child_by_field_name("pattern"),
        ),
        "type_binding" => (DefunKind::Type, node.child_by_field_name("name")),
        "module_binding" => (DefunKind::Module, child(node, "module_name")),
        "class_binding" => (DefunKind::Type, child(node, "class_name")),
        "class_type_binding" => (DefunKind::Interface, child(node, "class_type_name")),
        _ => return None,
    };
    Some((kind, name_or_start(node, name)))
}

/// The item `node` is, if it is one that has no `and`.
fn item(node: Node) -> Option<Defun> {
    // The word `external` has the name of its item.
    if !node.is_named() {
        return None;
    }
    let (kind, name) = match node.kind() {
        "value_specification" => {
            let is_function = node
                .child_by_field_name("type")
                .is_some_and(|it| it.kind() == "function_type");
            let kind = if is_function {
                DefunKind::Function
            } else {
                DefunKind::Constant
            };
            (kind, value_name(node))
        }
        "external" => (DefunKind::Function, value_name(node)),
        "exception_definition" => (
            DefunKind::Type,
            child(node, "constructor_declaration").and_then(|it| child(it, "constructor_name")),
        ),
        "module_type_definition" => (DefunKind::Interface, child(node, "module_type_name")),
        "method_definition" | "method_specification" => {
            (DefunKind::Method, child(node, "method_name"))
        }
        _ => return None,
    };
    Some(Defun {
        range: node.byte_range(),
        name: name_or_start(node, name),
        kind,
    })
}

fn name_or_start(node: Node, name: Option<Node>) -> Range<usize> {
    name.map_or(node.start_byte()..node.start_byte(), |name| {
        name.byte_range()
    })
}

fn value_name(node: Node) -> Option<Node> {
    child(node, "value_name").or_else(|| child(node, "parenthesized_operator"))
}

/// The first child of `node` of `kind`, among its first few.
fn child<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .take(MOST_PARTS)
        .find(|child| child.kind() == kind)
}

/// Whether the `let` binding `node` has a parameter, or is a `fun` or a `function`.
fn is_function(node: Node) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).take(MOST_PARTS).any(|part| {
        matches!(
            part.kind(),
            "parameter" | "fun_expression" | "function_expression"
        )
    })
}
