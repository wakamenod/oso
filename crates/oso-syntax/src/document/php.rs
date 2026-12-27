//! The HTML around a PHP file's code (ADR 0366): where it is, by the file's own tree, and its colours.
//! All of it is one text for HTML's grammar, read as a part beside PHP's tree (`parts`), so
//! `<a href="<?= $url ?>">` is one tag.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - PHP's tree says which `?>` ends the code: one in a string does not, and one in a comment does.
//! - The first [`MOST_TEXTS`] pieces of HTML are read. What follows them stays plain, not misread.
//! - Code in the HTML, a `<script>` or a `<style>`, is plain: it is a level deeper.

use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use tree_sitter::{Node, Tree, TreeCursor};

use super::highlight::Piece;
use super::parts::{Trees, clip, filled, meeting};
use super::{Document, Parsed, Spent, Stopwatch};
use crate::language::Language;
use crate::pending::Pending;
use crate::queries::Queries;

/// The most pieces of HTML read, as each costs HTML's parse a little for every token
/// ([`oso_core::vue::MOST_HOLES`]).
const MOST_TEXTS: usize = 1_000;

impl Document {
    /// Parses a PHP file, then the HTML around its code, until `deadline`, timed by `watch`, started
    /// now. `None` once both trees are current, as for a parse.
    pub(super) fn read_php(&mut self, deadline: Instant, mut watch: Stopwatch) -> Option<Parsed> {
        if !self.parts.as_ref().is_some_and(|trees| trees.beside) {
            if let Some(parsed) = self.parse_until(deadline, &watch) {
                return Some(parsed);
            }
            self.current = false;
            let html = self.tree.as_ref().map(|tree| around(&self.text, tree));
            let found = html.filter(|html| !html.is_empty());
            let found = found.map(|html| (Language::Html, html));
            let trees = self.parts.get_or_insert_with(Trees::new);
            trees.set(&self.text, found.into_iter().collect(), Pending::apart());
            trees.beside = true;
            watch = watch.again();
        }
        let spent = self
            .running
            .take()
            .map_or(Spent::default(), |(_, spent)| spent);
        let parsed = self.read_parts(spent, deadline, watch);
        if let Some(trees) = &mut self.parts {
            trees.beside = parsed.is_some();
        }
        parsed
    }

    /// `outcome`, how `piece` went by the file's own tree, with the colours of the HTML in it.
    pub(super) fn with_html(
        &mut self,
        queries: &mut Queries,
        (piece, outcome): (Range<usize>, Piece),
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        let Piece::Done(runs, blocks, defuns) = outcome else {
            return (piece, outcome);
        };
        let Some(mut trees) = self.parts.take() else {
            return (piece, Piece::Done(runs, blocks, defuns));
        };
        let html = meeting(trees.ranges(Language::Html), &piece);
        // Clipped even where the HTML has no colours: PHP's grammar takes a `// a` after a `?>` for a
        // comment.
        let code = between(html, &piece);
        let outcome = match self.paint_parts(queries, &mut trees, &piece, deadline) {
            Ok((mut painted, _)) => {
                clip(runs, piece.start, &code, &mut painted);
                Piece::Done(filled(&piece, painted), blocks, defuns)
            }
            Err(outcome) => outcome,
        };
        self.parts = Some(trees);
        (piece, outcome)
    }
}

/// What of `piece` none of `ranges`, in order and apart, holds.
fn between(ranges: &[Range<usize>], piece: &Range<usize>) -> Vec<Range<usize>> {
    let mut from = piece.start;
    let mut found = Vec::with_capacity(ranges.len() + 1);
    for range in ranges {
        found.push(from..range.start.max(from));
        from = range.end;
    }
    found.push(from..piece.end.max(from));
    found
}

/// Where `text`, whose tree is `tree`, is not PHP: before the first tag, and from each `?>` to the next.
fn around(text: &Rope, tree: &Tree) -> Vec<Range<usize>> {
    let mut cursor = tree.walk();
    let mut found = Vec::new();
    let mut from = Some(0);
    for at in marks(text) {
        let node = match leaf_at(&mut cursor, at) {
            Leaf::Found(node) => node,
            Leaf::None => continue,
            Leaf::End => break,
        };
        match (node.kind(), from) {
            ("php_tag", Some(start)) => {
                found.push(start..node.start_byte());
                from = None;
                if found.len() == MOST_TEXTS {
                    break;
                }
            }
            ("php_end_tag", None) => from = Some(node.end_byte()),
            _ => {}
        }
    }
    if let Some(start) = from {
        found.push(start..text.len());
    }
    found.retain(|range| !range.is_empty());
    found
}

/// Where each `<?` and `?>` of `text` starts, in order.
fn marks(text: &Rope) -> impl Iterator<Item = usize> + '_ {
    let mut last = b' ';
    let bytes = text.chunks().flat_map(str::bytes).enumerate();
    bytes.filter_map(move |(at, byte)| {
        let found = matches!((last, byte), (b'<', b'?') | (b'?', b'>'));
        last = byte;
        found.then(|| at - 1)
    })
}

/// What [`leaf_at`] came to.
enum Leaf<'tree> {
    Found(Node<'tree>),
    /// No node holds the byte.
    None,
    /// The tree ends before it.
    End,
}

/// The smallest node that holds the byte `at`, from where `cursor` is on: it only goes forward, so
/// that all calls together pass each node once.
fn leaf_at<'tree>(cursor: &mut TreeCursor<'tree>, at: usize) -> Leaf<'tree> {
    loop {
        let node = cursor.node();
        if node.end_byte() <= at {
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return Leaf::End;
                }
            }
        } else if node.start_byte() > at {
            return Leaf::None;
        } else if !cursor.goto_first_child() {
            return Leaf::Found(node);
        }
    }
}
