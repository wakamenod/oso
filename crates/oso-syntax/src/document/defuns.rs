//! The defuns of a piece of a document's text, as its language's definitions query finds them
//! (ADR 0190, step 7), with the piece's highlights and in the same slice.
//!
//! Must not depend on: buffers, windows or faces; it reads the tree, and runs only on the worker.
//!
//! - A defun is a match's `@definition.<kind>` capture, named by its `@name`, or from the first
//!   to the last of several, as Dart's `Point.origin`. A match that meets the piece counts, so a
//!   defun that holds the piece is found again with its extent.
//! - Dart's, Java's and Kotlin's grammars put a definition's annotations in its node, and Swift's its
//!   attributes: the defun starts after them, on the line its head is on, as one found by its line
//!   does (ADR 0343, ADR 0346, ADR 0356, ADR 0359). So do PHP's and C#'s after their attributes (ADR 0366, ADR 0390). So does Kotlin's after its context parameters.
//! - `@definition.mark` is no definition: one of the previews a function stands for (ADR 0360). Nor is
//!   `@definition.annotation`, another annotation, which can stand for previews. Nor is
//!   `@definition.test`, which says that the function after it, or at it, is a test (ADR 0361), nor
//!   `@definition.case` and `@definition.suite`, a call that is a test or holds some.
//! - A Dockerfile's tree has no node for a stage, only its `FROM` line: where each ends is worked
//!   out from where the next starts, once all is highlighted (ADR 0349).
//! - A Makefile's rule goes on over the blank lines after its recipe, and over a conditional there
//!   that holds rules of its own: it ends with the last thing of its recipe (ADR 0349).
//! - Of two matches of one node, the earlier pattern's kind wins: in Rust, an `impl`'s
//!   function is a method.
//! - A match with a `@top` capture counts only where that node stands directly in the file. The
//!   query does not say so itself: a pattern that starts at the file would look at every node there
//!   for each piece, and take time by the square of the file (ADR 0111).
//! - Haskell's grammar has a node for a function's signature and for each equation: `haskell` makes
//!   them one (ADR 0375).
//! - OCaml's are found by a walk of the tree, with no query (ADR 0378): `ocaml` says why.
//! - A piece the slice stops is done again; one past the match limit finds none.

use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use oso_core::syntax::{Defun, Defuns};
use tree_sitter::{Node, QueryCapture, Tree};

use super::Document;
use super::highlight::{Piece, run_by_match};
use crate::language::Language;
use crate::queries::{Defined, Kind, Queries};

/// The most nodes read to tell whose a conditional after a recipe is, and the most of them passed.
const MOST_NODES: usize = 1000;

/// How many lines above the next stage are looked at for where a stage ends.
const MOST_ABOVE: usize = 100;

/// The most parts of a Dart string that are looked at for code: a name is shorter than that.
const MOST_PARTS: usize = 512;

/// Whether the defuns of `language` are found by a walk of its tree, with no query.
pub(super) fn by_walk(language: Language) -> bool {
    matches!(language, Language::Ocaml | Language::OcamlInterface)
}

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
        language: Language,
        queries: &Queries,
        tree: &Tree,
        piece: Range<usize>,
        deadline: Instant,
    ) -> Result<Option<Vec<Defun>>, Piece> {
        if by_walk(language) {
            let found = ocaml::find(tree, &self.text, &piece, deadline).ok_or(Piece::Stopped)?;
            return Ok(Some(found));
        }
        let Some(prepared) =
            Defined::of(language).and_then(|defined| queries.get(Kind::Definitions(defined)))
        else {
            return Ok(None);
        };
        let mut found: Vec<(Defun, usize)> = Vec::new();
        // The Haskell function found last: its other nodes give it again.
        let mut joined = 0..0;
        let beside = piece.clone();
        let code_end = haskell::code_end(&self.text, tree);
        let outcome = run_by_match(
            &prepared.query,
            tree,
            &self.text,
            piece,
            deadline,
            |pattern, captures| {
                if language == Language::Haskell
                    && let Some(node) = haskell::declaration(captures)
                {
                    let again = joined.start <= node.start_byte()
                        && haskell::end_of(&self.text, code_end, node) <= joined.end;
                    if !again && let Some(defun) = haskell::function(&self.text, code_end, node) {
                        joined = defun.range.clone();
                        found.push((defun, pattern));
                    }
                    return;
                }
                let elsewhere = |capture: &QueryCapture| {
                    Some(capture.index) == prepared.top && !is_top(tree, capture.node)
                };
                if captures.iter().any(elsewhere) {
                    return;
                }
                let defun = captures.iter().find_map(|capture| {
                    let kind = (*prepared.kinds.get(capture.index as usize)?)?;
                    let node = capture.node;
                    let end = if language == Language::Haskell {
                        haskell::end_of(&self.text, code_end, node)
                    } else {
                        end_of(node)
                    };
                    Some((after_annotations(node)..end, kind))
                });
                let Some((range, kind)) = defun else {
                    return;
                };
                let name = captures
                    .iter()
                    .filter(|capture| Some(capture.index) == prepared.name)
                    .map(|capture| name_in(capture.node))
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
        if language == Language::Haskell {
            let beside = haskell::beside(&self.text, code_end, tree.root_node(), &beside);
            found.extend(beside.into_iter().map(|defun| (defun, 0)));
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

/// Puts `found`, the defuns of `piece`, in `defuns` in place of those that were there.
pub(super) fn put(
    language: Language,
    defuns: &mut Defuns,
    piece: &Range<usize>,
    found: Vec<Defun>,
) {
    if matches!(language, Language::Haskell | Language::Literate) {
        for function in haskell::reaching_out(piece, &found) {
            // The tests in it stay: `found` has only those that meet the piece.
            let meets =
                |mark: &&Defun| mark.range.start < function.end && function.start < mark.range.end;
            let marks = defuns.marks().filter(meets).cloned().collect();
            defuns.replace(function, marks);
        }
    }
    defuns.replace(piece.clone(), found);
}

/// Whether `node` stands directly in the file, and the file was read as one. It asks the root which
/// of its children holds the node, a step for each time the tree halves its long lists.
fn is_top(tree: &Tree, node: Node) -> bool {
    let root = tree.root_node();
    !root.is_error() && root.child_with_descendant(node) == Some(node)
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

/// What `node` says as a name: a string's is what stands between its quotes (ADR 0360), which
/// Kotlin's grammar leaves out of the tree. Dart's is the string as written, or nothing where code
/// is in it: a `$name` is, in quotes of either kind.
fn name_in(node: Node) -> Range<usize> {
    let (first, last) = (
        node.child(0),
        node.child(node.child_count().saturating_sub(1)),
    );
    match (node.kind(), first.zip(last)) {
        ("line_string_literal", Some((open, close))) => {
            open.end_byte()..close.start_byte().max(open.end_byte())
        }
        ("string_literal", Some((first, _))) if first.kind().contains("string_literal") => {
            if is_filled_in(node) {
                node.start_byte()..node.start_byte()
            } else {
                node.byte_range()
            }
        }
        ("string_literal", Some((first, last))) => first.start_byte()..last.end_byte(),
        ("string_literal", None) => node.start_byte()..node.start_byte(),
        _ => node.byte_range(),
    }
}

/// Whether code is in the Dart string `node`, one literal or several side by side, or may be: one of
/// very many parts is not read to its end.
fn is_filled_in(node: Node) -> bool {
    let mut parts = 0;
    let mut literals = node.walk();
    node.children(&mut literals).any(|literal| {
        let mut inside = literal.walk();
        parts += 1;
        literal.children(&mut inside).any(|part| {
            parts += 1;
            parts > MOST_PARTS || part.kind() == "template_substitution"
        }) || parts > MOST_PARTS
    })
}

/// Where `node` ends: a Makefile's rule or `define` with the last thing in it, and not the line
/// break and the blank lines after that, which are in its node, nor the conditionals after a recipe
/// that are no part of it. A Swift macro with its closure, where the grammar hangs that on a call
/// around the macro.
fn end_of(node: Node) -> usize {
    let mut cursor = node.walk();
    match node.kind() {
        "rule" | "define_directive" => {}
        // A Justfile's, whose line breaks are no nodes.
        "recipe" => {
            while cursor.goto_last_child() {}
            return cursor.node().end_byte();
        }
        // Swift's, that ends the file with no line break after it.
        "macro_invocation" => {
            let closure = node.next_sibling().filter(|next| {
                let first = next.child(0).map(|child| child.kind());
                next.kind() == "call_suffix" && first == Some("lambda_literal")
            });
            return closure.unwrap_or(node).end_byte();
        }
        _ => return node.end_byte(),
    }
    while !matches!(cursor.node().kind(), "recipe_line" | "prerequisites")
        && cursor.goto_last_child()
    {
        for _ in 0..MOST_NODES {
            let own = match cursor.node().kind() {
                "conditional" => is_a_recipes(cursor.node()),
                // What stands between such conditionals goes with them.
                "comment" => cursor
                    .node()
                    .next_sibling()
                    .is_none_or(|next| next.kind() != "conditional"),
                _ => true,
            };
            if own || !cursor.goto_previous_sibling() {
                break;
            }
        }
    }
    cursor.node().end_byte()
}

/// Whether `conditional`, which the grammar puts in the recipe above it, holds recipe lines alone:
/// one with a rule or an assignment in it stands after the recipe.
fn is_a_recipes(conditional: Node) -> bool {
    let mut cursor = conditional.walk();
    let mut more = cursor.goto_first_child();
    for _ in 0..MOST_NODES {
        if !more {
            break;
        }
        let node = cursor.node();
        let inside = match node.kind() {
            "conditional" | "elsif_directive" | "else_directive" => true,
            "recipe_line" | "comment" | "ifeq_directive" | "ifneq_directive"
            | "ifdef_directive" | "ifndef_directive" => false,
            _ if node.is_named() => return false,
            _ => false,
        };
        more = inside && cursor.goto_first_child();
        while !more {
            more = cursor.goto_next_sibling();
            if !more && !cursor.goto_parent() {
                break;
            }
        }
    }
    true
}

/// Where `node` starts past the annotations or attributes it starts with, and the comments after
/// them. Swift's, Java's and Kotlin's are the first of their `modifiers`.
fn after_annotations(node: Node) -> usize {
    let mut cursor = node.walk();
    if !cursor.goto_first_child() {
        return node.start_byte();
    }
    let modifiers = cursor.node().kind() == "modifiers";
    if modifiers {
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
        // The modifiers are attributes or annotations alone: past them, in the definition.
        if !modifiers || !cursor.goto_parent() || cursor.node() == node {
            return node.start_byte();
        }
    }
}

/// Whether `node` is one of Dart's, Java's or Kotlin's annotations or of Swift's, C#'s or PHP's attributes,
/// Kotlin's context parameters, or a line of Just's.
fn is_annotation(node: Node) -> bool {
    matches!(
        node.kind(),
        "annotation"
            | "marker_annotation"
            | "attribute"
            | "attributes"
            | "attribute_list"
            | "context_receiver"
    )
}

mod haskell;
#[cfg(test)]
mod marked_tests;
mod ocaml;
#[cfg(test)]
mod tests;
