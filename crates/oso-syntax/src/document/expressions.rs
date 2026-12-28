//! The code in a Vue template (ADR 0367, step 4): what is inside `{{ }}` and a directive's value, read by
//! JavaScript's or TypeScript's grammar and painted over the HTML. A Blade template's short pieces of PHP
//! are read so too (ADR 0372).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and HTML's tree, and runs only on
//! the worker.
//!
//! - Each is parsed on its own when its piece is painted, and its tree is not kept: as one text, one
//!   expression would run on into the next.
//! - It is read as Vue reads it ([`Reads`]), in a small text of its own with what that needs around
//!   it. Nothing is painted past the code's own end, whatever the grammar makes of it.
//! - One longer than [`MOST`] keeps the colours it has without this: a piece that meets one takes in all of it.
//! - None is read once highlighting took half of its limit, so that the document keeps the rest of its colours.
//! - Children are walked with a `TreeCursor`, never by recursion.

use std::cell::Cell;
use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight;
use tree_sitter::{ParseOptions, ParseState, Parser, Tree};

use super::highlight::{Piece, run};
use super::{Document, until};
use crate::language::Language;
use crate::paint::Capture;
use crate::queries::{Kind, Queries};

/// The most bytes of one expression read as code.
pub(super) const MOST: usize = 4 << 10;

/// What Vue takes a piece of code for, which says what is put around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reads {
    /// A value: `{ a: b }` is an object.
    Value,
    /// What an event does: one statement or more.
    Statements,
    /// What a slot or a loop names: `{ item }` takes `item` out of an object.
    Names,
    /// PHP: a value, or a call's arguments.
    Arguments,
    /// PHP: what a `foreach` goes over, and what a `for` counts.
    Each,
    For,
}

impl Reads {
    /// What is put before and after the code. A comment in it ends with its line.
    const fn around(self) -> (&'static str, &'static str) {
        match self {
            Self::Value => ("(", "\n)"),
            Self::Statements => ("", ""),
            Self::Names => ("(", "\n) => 0"),
            Self::Arguments => ("f(", "\n);"),
            Self::Each => ("foreach (", "\n);"),
            Self::For => ("for (", "\n);"),
        }
    }
}

/// The code of one `{{ }}` or directive.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Expression {
    /// All of it, which is code or plain.
    pub(super) range: Range<usize>,
    /// What of it is read, and as what; two for a loop.
    parts: Vec<(Range<usize>, Reads)>,
    /// A loop's `in` or `of`.
    keyword: Option<Range<usize>>,
}

/// The language of a template's code, when the scripts are in `scripts`: TypeScript if one is.
pub(super) fn language(scripts: impl IntoIterator<Item = Language>) -> Language {
    let mut found = Language::JavaScript;
    for language in scripts {
        match language {
            Language::Tsx => return language,
            Language::TypeScript => found = language,
            _ => {}
        }
    }
    found
}

/// The code of `hole`, a `{{ }}` of `text` with its braces; `None` if it is too long.
pub(super) fn of_hole(text: &Rope, hole: &Range<usize>) -> Option<Expression> {
    if hole.len() > MOST {
        return None;
    }
    let read: String = text.chunks_in_range(hole.clone()).collect();
    let inside = read.strip_prefix("{{")?;
    let inside = inside.strip_suffix("}}").unwrap_or(inside);
    let start = hole.start + 2;
    let range = start..start + inside.len();
    Some(Expression {
        range: range.clone(),
        parts: vec![(range, Reads::Value)],
        keyword: None,
    })
}

/// The PHP at `range` in a Blade template, in the brackets of the directive `name` or of none; `None` if
/// it is too long.
pub(super) fn of_php(name: &str, range: Range<usize>) -> Option<Expression> {
    let reads = match name {
        "foreach" | "forelse" => Reads::Each,
        "for" => Reads::For,
        _ => Reads::Arguments,
    };
    (!range.is_empty() && range.len() <= MOST).then(|| Expression {
        range: range.clone(),
        parts: vec![(range, reads)],
        keyword: None,
    })
}

/// The quoted values of the attributes in `tree`, HTML's, that meet `piece` and are not too long, in
/// order, each without its quotes and with where the attribute's name is.
pub(super) fn values(tree: &Tree, piece: &Range<usize>) -> Vec<(Range<usize>, Range<usize>)> {
    let mut found = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if node.start_byte() >= piece.end {
            return found;
        }
        if node.end_byte() > piece.start {
            if node.kind() == "attribute" {
                let name = node.child(0).map(|name| name.byte_range());
                let value = node.child(node.child_count().saturating_sub(1));
                let quoted = value.filter(|value| {
                    value.kind() == "quoted_attribute_value" && value.byte_range().len() <= MOST
                });
                if let (Some(name), Some(value)) = (name, quoted) {
                    // An unclosed one has a quote of no length.
                    let quote =
                        |at: u32| value.child(at).map_or(0, |quote| quote.byte_range().len());
                    let last = value.child_count().saturating_sub(1);
                    let inside = value.start_byte() + quote(0)..value.end_byte() - quote(last);
                    if inside.start <= inside.end {
                        found.push((name, inside));
                    }
                }
            } else if cursor.goto_first_child() {
                continue;
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return found;
            }
        }
    }
}

/// The code of the attribute named at `name` with the value at `value`, if it is a directive.
pub(super) fn of_directive(
    text: &Rope,
    name: &Range<usize>,
    value: &Range<usize>,
) -> Option<Expression> {
    if name.len() > MOST || value.is_empty() {
        return None;
    }
    let name: String = text.chunks_in_range(name.clone()).collect();
    // `v-on:click.once` is the directive `v-on`.
    let directive = name.split([':', '.']).next().unwrap_or("");
    let reads = match name.as_bytes().first()? {
        b':' | b'.' => Reads::Value,
        b'@' => Reads::Statements,
        b'#' => Reads::Names,
        _ if directive == "v-on" => Reads::Statements,
        _ if directive == "v-slot" => Reads::Names,
        _ if directive.starts_with("v-") => Reads::Value,
        _ => return None,
    };
    let whole = || Expression {
        range: value.clone(),
        parts: vec![(value.clone(), reads)],
        keyword: None,
    };
    if directive != "v-for" {
        return Some(whole());
    }
    let read: String = text.chunks_in_range(value.clone()).collect();
    let Some(at) = loop_word(&read) else {
        return Some(whole());
    };
    let names = read[..at].trim_end();
    let start = names.len() - names.trim_start().len();
    let mut names = value.start + start..value.start + names.len();
    // The names may stand in brackets, which come with `Reads::Names`.
    let bytes = read.as_bytes();
    if names.len() >= 2 && bytes[start] == b'(' && bytes[names.end - value.start - 1] == b')' {
        names = names.start + 1..names.end - 1;
    }
    let word = value.start + at..value.start + at + 2;
    Some(Expression {
        range: value.clone(),
        parts: vec![(names, Reads::Names), (word.end..value.end, Reads::Value)],
        keyword: Some(word),
    })
}

/// Where the first `in` or `of` of `read`, a loop's code, is, with white space around it.
fn loop_word(read: &str) -> Option<usize> {
    read.as_bytes()
        .windows(4)
        .position(|four| {
            four[0].is_ascii_whitespace()
                && matches!(&four[1..3], b"in" | b"of")
                && four[3].is_ascii_whitespace()
        })
        .map(|at| at + 1)
}

/// `piece` with all of each of `ranges` that it meets.
pub(super) fn whole<'a>(
    piece: &Range<usize>,
    ranges: impl IntoIterator<Item = &'a Range<usize>>,
) -> Range<usize> {
    let mut whole = piece.clone();
    for range in ranges {
        if range.start < piece.end && range.end > piece.start {
            whole.start = whole.start.min(range.start);
            whole.end = whole.end.max(range.end);
        }
    }
    whole
}

impl Document {
    /// Adds the captures of `expression`, read in `language`, to `captures`, as of `layer`. `None` when
    /// it was read to its end, or how the piece went if it was not. Its language's query is compiled.
    pub(super) fn read_expression(
        &mut self,
        queries: &Queries,
        (expression, language): (&Expression, Language),
        layer: u8,
        deadline: Instant,
        captures: &mut Vec<Capture>,
    ) -> Option<Piece> {
        let prepared = queries.get(Kind::Highlights(language))?;
        // What has no colour of its own is plain, not a string as the attribute's value.
        captures.push(Capture {
            range: expression.range.clone(),
            layer,
            pattern: usize::MAX,
            class: None,
        });
        if let Some(keyword) = &expression.keyword {
            captures.push(Capture {
                range: keyword.clone(),
                layer,
                pattern: 0,
                class: Some(Highlight::Keyword),
            });
        }
        for (range, reads) in &expression.parts {
            if Instant::now() >= deadline {
                return Some(Piece::Stopped);
            }
            let (before, after) = reads.around();
            let mut read = String::with_capacity(before.len() + range.len() + after.len());
            read.push_str(before);
            read.extend(self.text.chunks_in_range(range.clone()));
            read.push_str(after);
            let Some(tree) = self.parse_expression(language, &read, deadline) else {
                return (Instant::now() >= deadline).then_some(Piece::Stopped);
            };
            let read = Rope::from(read.as_str());
            let outcome = run(
                &prepared.query,
                &tree,
                &read,
                0..read.len(),
                deadline,
                |node, pattern, index| {
                    let class = prepared.classes.get(index as usize).copied().flatten();
                    let from = node.start_byte().max(before.len()) - before.len();
                    let to = node.end_byte().max(before.len()) - before.len();
                    let found = range.start + from..range.start + to.min(range.len());
                    if found.start < found.end && (class.is_some() || prepared.plain == Some(index))
                    {
                        captures.push(Capture {
                            range: found,
                            layer,
                            pattern,
                            class,
                        });
                    }
                },
            );
            match outcome {
                // Past the match limit: what was found stays.
                None | Some(Piece::Limit) => {}
                stopped => return stopped,
            }
        }
        None
    }

    /// Parses `read`, one expression's text, in `language` until `deadline`.
    fn parse_expression(
        &mut self,
        language: Language,
        read: &str,
        deadline: Instant,
    ) -> Option<Tree> {
        let parser: &mut Parser = self.nested_parser(language)?;
        parser.set_included_ranges(&[]).ok()?;
        let stopped = Cell::new(false);
        let mut progress = until::<ParseState>(deadline, &stopped);
        let options = ParseOptions::new().progress_callback(&mut progress);
        let bytes = read.as_bytes();
        let mut from = |at: usize, _| bytes.get(at..).unwrap_or(&[]);
        let tree = parser.parse_with_options(&mut from, None, Some(options));
        if tree.is_none() {
            parser.reset();
        }
        tree
    }
}
