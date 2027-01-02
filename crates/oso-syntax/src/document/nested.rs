//! Text another grammar parses inside a host's text: Markdown's inline text and fenced code
//! (ADR 0111), HTML's `<script>` and `<style>` elements (ADR 0157), the shell
//! commands of Dockerfiles, Makefiles and Justfiles (ADR 0349), PHP's heredocs (ADR 0366), JavaScript's and TypeScript's template strings in GraphQL (ADR 0388), the branches after an `#else` in C# (ADR 0390), and Org's src blocks (ADR 0228). A
//! piece widens to the whole of such text it meets, to one large block of code at most in
//! Markdown, HTML and Org; each text is parsed on its own
//! with its grammar and highlighted over the host's captures; and the blocks of code another
//! grammar painted are kept, so that one that no longer holds such code is highlighted again.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - Which text is such text, and in which language, is each host's rule: [`super::inline`]
//!   for Markdown, [`super::embedded`] for HTML, [`super::shell`] for the build files, [`super::heredoc`] for PHP,
//!   [`super::template`] for JavaScript and TypeScript, [`super::branches`] for C#, and
//!   [`super::org`]'s table for Org, which gives byte ranges rather than nodes. This module only follows it.
//! - A nested text is parsed in its ranges: a node's range less its named children (Markdown's
//!   block continuations), as Markdown's injection query says, or an Org block's body. It is
//!   read from the rope, and its tree is not kept.
//! - SQL has no grammar: its reader reads the ranges one after another ([`super::line_reader`]).
//! - A Vue component is read as its parts, each with its own grammar ([`super::vue`]).
//! - Children are walked with a `TreeCursor`, never by recursion.

use std::cell::Cell;
use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use tree_sitter::{InputEdit, Node, ParseOptions, ParseState, Parser, Tree};

use super::highlight::{Piece, lines, run};
use super::shell::{just, recipe};
use super::slow::Slow;
use super::{Document, branches, embedded, heredoc, inline, shell, template, until};
use crate::edit::point;
use crate::language::Language;
use crate::paint::Capture;
use crate::queries::{Host, Kind, Queries};

/// The ranges of one nested text, in order, and the grammar it is in.
pub(super) type NestedText = (Vec<tree_sitter::Range>, Language);

/// What other grammars parse in a piece, in order: Markdown's inline nodes, and the code
/// (fenced code's content, an HTML element's text or an Org block's body) with the language
/// each is in.
#[derive(Default)]
pub(super) struct Nested<'tree> {
    pub(super) inlines: Vec<Node<'tree>>,
    pub(super) code: Vec<NestedText>,
    /// Each piece of code's whole block: a fence with its delimiters and info string, an
    /// element with its tags.
    pub(super) blocks: Vec<Range<usize>>,
    /// What inside the code keeps the host's colours, as a Makefile's `$(CC)`, in order.
    pub(super) kept: Vec<Range<usize>>,
}

/// What a host's rule makes of a node its injection query found.
pub(super) enum Found<'tree> {
    /// Markdown's inline text, parsed with the inline grammar.
    Inline(Node<'tree>),
    /// Code: the ranges of its text, in a language oso parses.
    Code(Vec<tree_sitter::Range>, Language),
    /// Code in which ranges keep the host's colours, those in order, and the whole block it is
    /// painted with, which holds the node.
    Within(NestedText, Vec<Range<usize>>, Range<usize>),
    /// Nothing another grammar parses in this range, whatever nodes are in it.
    Plain(Range<usize>),
    /// Nothing another grammar parses here.
    Skip,
}

/// `piece` widened to the whole of each node of `host`'s tree it meets whose text another
/// grammar parses, with those texts; or how the piece went if the query to find them did not
/// run to its end. Those `slow` lists are left plain, and noted there as met. A Markdown or HTML piece takes in one block past its own bytes at most
/// ([`one_past`]). Such nodes never overlap one another, as one inside code found is that code's,
/// so the ones the widened piece meets are those.
pub(super) fn widen<'tree>(
    text: &Rope,
    queries: &Queries,
    tree: &'tree Tree,
    (host, piece, slow): (Host, Range<usize>, &mut Slow),
    deadline: Instant,
) -> Result<(Range<usize>, Nested<'tree>), Piece> {
    let Some(injections) = queries.get(Kind::Injections(host)) else {
        return Err(Piece::Limit);
    };
    let rule = match host {
        Host::Markdown => inline::found,
        Host::Html => embedded::found,
        Host::Dockerfile => shell::found,
        Host::Make => recipe::found,
        Host::Just => just::found,
        Host::Php => heredoc::found,
        Host::JavaScript | Host::TypeScript | Host::Tsx => template::found,
        Host::CSharp => branches::found,
    };
    let mut widened = piece.clone();
    let mut nested = Nested::default();
    let mut plain = 0..0;
    let outcome = run(
        &injections.query,
        tree,
        text,
        piece.clone(),
        deadline,
        |node, _, _| {
            let (start, end) = (node.start_byte(), node.end_byte());
            let inside = |block: &Range<usize>| block.start <= start && end <= block.end;
            if nested.blocks.last().is_some_and(inside) || inside(&plain) {
                return;
            }
            match rule(text, node) {
                Found::Code(..) if slow.holds(start) => {
                    slow.met.push(start..end);
                    return;
                }
                Found::Code(ranges, language) => {
                    nested.code.push((ranges, language));
                    nested.blocks.push(node.byte_range());
                }
                Found::Within(code, kept, block) => {
                    nested.code.push(code);
                    nested.kept.extend(kept);
                    widened.start = widened.start.min(block.start);
                    widened.end = widened.end.max(block.end);
                    nested.blocks.push(block);
                }
                Found::Plain(range) => {
                    plain = range;
                    return;
                }
                Found::Inline(node) => {
                    if nested.inlines.last() == Some(&node) {
                        return;
                    }
                    nested.inlines.push(node);
                }
                Found::Skip => return,
            }
            widened.start = widened.start.min(node.start_byte());
            widened.end = widened.end.max(node.end_byte());
        },
    );
    match outcome {
        Some(outcome) => Err(outcome),
        None => {
            if matches!(host, Host::Markdown | Host::Html) {
                one_past(&piece, &mut widened, &mut nested, slow);
            }
            Ok((widened, nested))
        }
    }
}

/// Holds `widened`, `piece` widened to `nested`, to one block of code past the piece's own
/// bytes, as an Org piece is: a block the piece starts in, or that starts with it and runs past
/// its end, is the piece alone; at one that starts later and runs past its end, the piece ends.
/// So blocks within a piece shrink with it when they are slow, and no two large ones add up.
fn one_past(
    piece: &Range<usize>,
    widened: &mut Range<usize>,
    nested: &mut Nested,
    slow: &mut Slow,
) {
    // A block that ends where the piece starts is none of it, and would not get it on.
    let past = |block: &Range<usize>| {
        block.end > piece.start && (block.start < piece.start || block.end > piece.end)
    };
    let Some(at) = nested.blocks.iter().position(past) else {
        return;
    };
    let block = nested.blocks[at].clone();
    if block.start <= piece.start {
        nested.code = nested.code.drain(at..=at).collect();
        nested.blocks = vec![block.clone()];
        nested.inlines.clear();
        slow.met.clear();
        *widened = block;
    } else {
        nested.code.truncate(at);
        nested.blocks.truncate(at);
        nested.inlines.retain(|node| node.end_byte() <= block.start);
        slow.met.retain(|met| met.end <= block.start);
        widened.end = block.start;
    }
}

impl Document {
    /// What other grammars parse of `piece` of `tree`, as [`widen`] finds it. A script's query for that is compiled when
    /// a piece that may need it is first met, and the piece is done again.
    pub(super) fn nested_in<'tree>(
        &mut self,
        queries: &mut Queries,
        tree: &'tree Tree,
        piece: Range<usize>,
        deadline: Instant,
    ) -> Result<(Range<usize>, Nested<'tree>), Piece> {
        let host = Host::of(self.language).filter(|host| match host {
            Host::CSharp => branches::may_be_in(&self.text, &piece),
            host => !host.is_rare() || template::may_be_in(&self.text, &piece),
        });
        let Some(host) = host else {
            return Ok((piece, Nested::default()));
        };
        if !queries.tried(Kind::Injections(host)) {
            queries.prepare(Kind::Injections(host));
            return Err(Piece::Compiled);
        }
        let at = (host, piece, &mut self.slow);
        widen(&self.text, queries, tree, at, deadline)
    }

    /// Adds the captures of the nested texts `texts`, each with its grammar, which `widen` or
    /// Org's table found, cut to `piece`, to `captures` as of `layer`; `blocks` are the whole
    /// blocks of those that are code. `None` when every one ran to its end, or how the piece
    /// went if one did not.
    pub(super) fn highlight_nested(
        &mut self,
        queries: &Queries,
        (texts, blocks): (Vec<NestedText>, &[Range<usize>]),
        at: (Range<usize>, u8),
        deadline: Instant,
        captures: &mut Vec<Capture>,
    ) -> Option<Piece> {
        for (index, text) in texts.into_iter().enumerate() {
            let started = Instant::now();
            let outcome = if text.1 == Language::Vue {
                self.highlight_component(queries, &text.0, &at, deadline, captures)
            } else {
                self.highlight_text(queries, text, &at, deadline, captures)
            };
            if let Some(block) = blocks.get(index) {
                self.slow.ran(block, started);
            }
            if outcome.is_some() {
                return outcome;
            }
        }
        None
    }

    /// Adds the captures of one nested text, as [`Self::highlight_nested`] does.
    pub(super) fn highlight_text(
        &mut self,
        queries: &Queries,
        (ranges, language): NestedText,
        (piece, layer): &(Range<usize>, u8),
        deadline: Instant,
        captures: &mut Vec<Capture>,
    ) -> Option<Piece> {
        let layer = *layer;
        if let Some(reader) = super::line_reader::of(language) {
            (reader.nested)(&self.text, &ranges, (piece, layer), captures);
            return None;
        }
        // Nothing to paint it with: it is not parsed.
        queries.get(Kind::Highlights(language))?;
        let Some(nested) = self.parse_nested(language, &ranges, deadline) else {
            return (Instant::now() >= deadline).then_some(Piece::Stopped);
        };
        let text = (ranges, language);
        self.paint_text(
            queries,
            (&nested, &text),
            &(piece.clone(), layer),
            deadline,
            captures,
        )
    }

    /// Adds the captures of `nested`, the tree of a nested text, as [`Self::highlight_nested`] does.
    pub(super) fn paint_text(
        &self,
        queries: &Queries,
        (nested, (ranges, language)): (&Tree, &NestedText),
        (piece, layer): &(Range<usize>, u8),
        deadline: Instant,
        captures: &mut Vec<Capture>,
    ) -> Option<Piece> {
        let layer = *layer;
        // Code whose grammar's query did not compile stays plain, as code of a language
        // oso does not parse does (ADR 0147). The hosts' own are compiled before any piece.
        let prepared = queries.get(Kind::Highlights(*language))?;
        let (Some(first), Some(last)) = (ranges.first(), ranges.last()) else {
            return None;
        };
        let range = first.start_byte.max(piece.start)..last.end_byte.min(piece.end);
        let found = |node: Node, pattern, index: u32| {
            let class = prepared.classes.get(index as usize).copied().flatten();
            if class.is_some() || prepared.plain == Some(index) {
                captures.push(Capture {
                    range: node.byte_range(),
                    layer,
                    pattern,
                    class,
                });
            }
        };
        run(&prepared.query, nested, &self.text, range, deadline, found)
    }

    /// Parses one nested text, in `ranges`, with `language` until `deadline`; `None` if it did
    /// not finish, or its ranges could not be set. It is read as if the text began with its first line: an error's
    /// repair is weighed by how far it is from the start of what is read, so the same code would else get another tree
    /// further down.
    pub(super) fn parse_nested(
        &mut self,
        language: Language,
        ranges: &[tree_sitter::Range],
        deadline: Instant,
    ) -> Option<Tree> {
        // Before the parser, which borrows the document.
        let text = self.text.clone();
        // From the line's start, as some scanners ask for a token's column.
        let (base, row) = ranges.first().map_or((0, 0), |first| {
            let point = first.start_point;
            (first.start_byte - point.column, point.row)
        });
        let own: Vec<_> = (ranges.iter().copied())
            .map(|mut range| {
                range.start_byte -= base;
                range.end_byte -= base;
                range.start_point.row -= row;
                range.end_point.row -= row;
                range
            })
            .collect();
        let parser = self.nested_parser(language)?;
        parser.set_included_ranges(&own).ok()?;
        let stopped = Cell::new(false);
        let mut progress = until::<ParseState>(deadline, &stopped);
        let stand_ins = match language {
            Language::MarkdownInline => inline::stand_ins(&text, ranges),
            _ => Vec::new(),
        };
        let mut read = inline::reader(&text, language.tail(), &stand_ins);
        let mut read = |byte, point| read(base + byte, point);
        let options = ParseOptions::new().progress_callback(&mut progress);
        let Some(mut tree) = parser.parse_with_options(&mut read, None, Some(options)) else {
            // The next node is another text: nothing of this parse is wanted.
            parser.reset();
            return None;
        };
        if base > 0 {
            // Its nodes go to where they are in the document.
            let start = tree_sitter::Point::new(0, 0);
            tree.edit(&InputEdit {
                start_byte: 0,
                old_end_byte: 0,
                new_end_byte: base,
                start_position: start,
                old_end_position: start,
                new_end_position: tree_sitter::Point::new(row, 0),
            });
        }
        Some(tree)
    }

    /// The parser of nested texts in `language`, made when first met.
    pub(super) fn nested_parser(&mut self, language: Language) -> Option<&mut Parser> {
        let at = match self.nested.iter().position(|(made, _)| *made == language) {
            Some(at) => at,
            None => {
                let mut parser = Parser::new();
                parser.set_language(&language.grammar()?).ok()?;
                self.nested.push((language, parser));
                self.nested.len() - 1
            }
        };
        self.nested.get_mut(at).map(|(_, parser)| parser)
    }

    /// Notes that `piece` was painted again, with other grammars over the blocks of code
    /// `blocks`: what such a grammar painted before past the piece's ends was not a block the
    /// piece met whole, so it holds such code no longer, and is to highlight again.
    pub(super) fn repainted(&mut self, piece: &Range<usize>, blocks: &[Range<usize>]) {
        if blocks.is_empty() && self.code_blocks.ranges().is_empty() {
            return;
        }
        // The blocks lie inside the piece, as it widened to each whole.
        let span = self.code_blocks.swap(piece.clone(), blocks);
        let stale = [span.start..piece.start, piece.end..span.end];
        let max_piece = self.max_piece;
        let stale: Vec<_> = stale
            .into_iter()
            .filter(|range| range.start < range.end)
            .map(|range| lines(&self.text, range, max_piece))
            .collect();
        if !stale.is_empty() {
            self.pending.add(stale);
        }
    }
}

/// The text of `range` copied into `buffer`, if it fits: a short name read without allocating.
pub(super) fn short_text<'buffer>(
    text: &Rope,
    range: Range<usize>,
    buffer: &'buffer mut [u8],
) -> Option<&'buffer mut [u8]> {
    if range.len() > buffer.len() {
        return None;
    }
    let mut len = 0;
    for chunk in text.chunks_in_range(range) {
        let slot = buffer.get_mut(len..len + chunk.len())?;
        slot.copy_from_slice(chunk.as_bytes());
        len += chunk.len();
    }
    buffer.get_mut(..len)
}

/// `range` of `text` as the ranges a parser includes: an Org block's body, or a part of a shell
/// command. None when it is
/// empty, as tree-sitter reads no ranges as the whole text.
pub(super) fn included(text: &Rope, range: Range<usize>) -> Vec<tree_sitter::Range> {
    if range.is_empty() {
        return Vec::new();
    }
    vec![tree_sitter::Range {
        start_byte: range.start,
        end_byte: range.end,
        start_point: point(text.offset_to_point(range.start)),
        end_point: point(text.offset_to_point(range.end)),
    }]
}

/// `node`'s range less its named children's, Markdown's block continuations, in order. Its
/// unnamed children are the block grammar's view of delimiters in the text, and stay in. An
/// HTML element's text has no children.
pub(super) fn own_ranges(node: Node) -> Vec<tree_sitter::Range> {
    let mut ranges = Vec::new();
    let (mut byte, mut point) = (node.start_byte(), node.start_position());
    let mut cursor = node.walk();
    if cursor.goto_first_child() {
        loop {
            let child = cursor.node();
            if child.is_named() && child.start_byte() > byte {
                ranges.push(tree_sitter::Range {
                    start_byte: byte,
                    end_byte: child.start_byte(),
                    start_point: point,
                    end_point: child.start_position(),
                });
            }
            if child.is_named() {
                (byte, point) = (child.end_byte(), child.end_position());
            }
            if !cursor.goto_next_sibling() {
                break;
            }
        }
    }
    if node.end_byte() > byte {
        ranges.push(tree_sitter::Range {
            start_byte: byte,
            end_byte: node.end_byte(),
            start_point: point,
            end_point: node.end_position(),
        });
    }
    ranges
}

#[cfg(test)]
mod tests;
