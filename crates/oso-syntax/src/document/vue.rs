//! Where a Vue component's trees are read (ADR 0367): the parts [`oso_core::vue`] finds, all of them
//! beside each other (`parts`), with no main tree; and the parts' own tags, which are painted here.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - HTML alone does not do: it reads the `<` of `{{ a < b }}` as a tag, and a script that closes
//!   itself as one that holds the rest of the file.
//! - In a fence or a block of Org the parts are read the same way, with no tree kept ([`texts`]).

use std::ops::Range;
use std::time::Instant;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight;
use oso_core::vue::{self, Code};

use super::highlight::Piece;
use super::nested::{NestedText, included};
use super::parts::{Found, MOST_TREES, Trees, clip, filled, meeting};
use super::{Document, Parsed, Spent, Stopwatch};
use crate::language::Language;
use crate::paint::{Capture, paint};
use crate::pending::Pending;
use crate::queries::{Kind, Queries};

/// The languages of `text`'s parts, with where each is, and the parts' tags.
fn split(text: &Rope) -> (Found, Pending) {
    let whole: String = text.chunks().collect();
    let read = vue::read(&whole);
    let mut tags = Pending::apart();
    tags.add(read.tags);
    let mut found = Found::new();
    for (range, code) in read.texts {
        let Some(language) = language(code) else {
            continue;
        };
        let at = found.iter().position(|(other, _)| *other == language);
        match at {
            Some(at) => found[at].1.push(range),
            None if found.len() < MOST_TREES as usize => found.push((language, vec![range])),
            None => {}
        }
    }
    (found, tags)
}

impl Document {
    /// Splits a component and parses each language's parts until `deadline`, timed by `watch`,
    /// started now, and marks what changed as to highlight again. `None` once every tree is
    /// current, as for a parse.
    pub(super) fn read_vue(&mut self, deadline: Instant, watch: Stopwatch) -> Option<Parsed> {
        if self.parts.is_none() {
            self.pending.all(self.highlights.len());
        }
        let trees = self.parts.get_or_insert_with(Trees::new);
        let spent = match self.running.take() {
            Some((_, spent)) => spent,
            None => {
                let (found, tags) = split(&self.text);
                trees.set(&self.text, found, tags);
                Spent::default()
            }
        };
        self.read_parts(spent, deadline, watch)
    }

    /// Highlights `piece` of a component from each tree it meets, and finds its defuns.
    pub(super) fn highlight_vue(
        &mut self,
        queries: &mut Queries,
        piece: Range<usize>,
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        let Some(mut trees) = self.parts.take() else {
            return (piece, Piece::Limit);
        };
        let found = self.paint_parts(queries, &mut trees, &piece, deadline);
        let tags = meeting(trees.tags.ranges(), &piece);
        let outcome = match found {
            Ok((mut painted, mut defuns)) => {
                if !tags.is_empty() {
                    let mut captures = Vec::new();
                    for tag in tags {
                        paint_tag(&self.text, tag, 0, &mut captures);
                    }
                    let runs = paint(&self.text, piece.clone(), captures);
                    clip(runs, piece.start, tags, &mut painted);
                }
                defuns.sort_by(|a, b| {
                    (a.range.start, b.range.end).cmp(&(b.range.start, a.range.end))
                });
                Piece::Done(filled(&piece, painted), Vec::new(), Some(defuns))
            }
            Err(outcome) => outcome,
        };
        self.parts = Some(trees);
        (piece, outcome)
    }
}

/// What the parts in `code` are read as, if oso reads it.
fn language(code: Code) -> Option<Language> {
    match code {
        Code::Html => Some(Language::Html),
        Code::JavaScript => Some(Language::JavaScript),
        Code::TypeScript => Some(Language::TypeScript),
        Code::Tsx => Some(Language::Tsx),
        Code::Css => Some(Language::Css),
        Code::Other => None,
    }
}

/// The texts of the component in `ranges` of `text`, a fence's or a block's, each in the language of
/// its part; with its tags painted into `captures`, as of `layer`, if there are any to add to.
pub(super) fn texts(
    text: &Rope,
    ranges: &[tree_sitter::Range],
    captures: Option<(&mut Vec<Capture>, u8)>,
) -> Vec<NestedText> {
    // The ranges one after another, and where each starts there.
    let mut whole = String::new();
    let mut starts = Vec::with_capacity(ranges.len());
    for range in ranges {
        starts.push(whole.len());
        whole.extend(text.chunks_in_range(range.start_byte..range.end_byte));
    }
    let in_text = |part: &Range<usize>| -> Vec<Range<usize>> {
        (ranges.iter().zip(&starts))
            .filter_map(|(range, &start)| {
                let len = range.end_byte - range.start_byte;
                let from = part.start.clamp(start, start + len) - start;
                let to = part.end.clamp(start, start + len) - start;
                (from < to).then(|| range.start_byte + from..range.start_byte + to)
            })
            .collect()
    };
    let read = vue::read(&whole);
    if let Some((captures, layer)) = captures {
        for tag in read.tags.iter().flat_map(in_text) {
            paint_tag(text, &tag, layer, captures);
        }
    }
    let mut texts: Vec<NestedText> = Vec::new();
    for (part, code) in &read.texts {
        let Some(language) = language(*code) else {
            continue;
        };
        let part = in_text(part)
            .into_iter()
            .flat_map(|range| included(text, range));
        // The template's pieces between its `{{ }}` are one text; each script is its own.
        let html = texts
            .iter_mut()
            .find(|(_, other)| language == Language::Html && *other == language);
        match html {
            Some((ranges, _)) => ranges.extend(part),
            None => texts.push((part.collect(), language)),
        }
    }
    texts
}

/// The grammar's query that `code`, met in a piece, needs and that no document had compiled yet.
pub(super) fn untried(text: &Rope, code: &[NestedText], queries: &Queries) -> Option<Kind> {
    let untried = |language| {
        let kind = Kind::Highlights(language);
        (!queries.tried(kind)).then_some(kind)
    };
    code.iter().find_map(|(ranges, language)| match language {
        Language::Vue => texts(text, ranges, None)
            .iter()
            .find_map(|&(_, language)| untried(language)),
        &language => untried(language),
    })
}

/// Adds the captures of `tag`, a part's own, as HTML's query has them.
fn paint_tag(text: &Rope, tag: &Range<usize>, layer: u8, captures: &mut Vec<Capture>) {
    let read: String = text.chunks_in_range(tag.clone()).collect();
    let mut add = |range: Range<usize>, class| {
        captures.push(Capture {
            range: tag.start + range.start..tag.start + range.end,
            layer,
            pattern: 0,
            class: Some(class),
        });
    };
    let start = read.len() - read.trim_start_matches(['<', '/']).len();
    let len = read[start..]
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .count();
    add(start..start + len, Highlight::Function);
    if start > 1 {
        return;
    }
    for (name, value) in vue::attributes(&read) {
        add(name, Highlight::Property);
        if let Some(value) = value {
            let quote = |at: Option<usize>| {
                usize::from(
                    at.is_some_and(|at| matches!(read.as_bytes().get(at), Some(b'"' | b'\''))),
                )
            };
            let (before, after) = (quote(value.start.checked_sub(1)), quote(Some(value.end)));
            add(value.start - before..value.end + after, Highlight::String);
        }
    }
}
