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

use super::expressions::{self, Expression};
use super::highlight::{MIN_PIECE, Piece};
use super::nested::{NestedText, included};
use super::parts::{Found, MOST_TREES, Trees, between, clip, filled, meeting};
use super::template::InScripts;
use super::{Document, Parsed, Spent, Stopwatch};
use crate::language::Language;
use crate::paint::{Capture, paint};
use crate::pending::Pending;
use crate::queries::{Kind, Queries};

/// The languages of `text`'s parts, with where each is, the parts' tags, and each `{{ }}`.
fn split(text: &Rope) -> (Found, Pending, Pending) {
    let whole: String = text.chunks().collect();
    let read = vue::read(&whole);
    let mut tags = Pending::apart();
    tags.add(read.tags);
    let mut holes = Pending::apart();
    holes.add(read.holes);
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
    (found, tags, holes)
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
                let (found, tags, holes) = split(&self.text);
                let before = expressions::language(trees.languages());
                trees.set(&self.text, found, tags);
                let anew = before != expressions::language(trees.languages());
                trees.set_holes(holes, anew);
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
        let (piece, code, graphql) = match self.code_in(queries, &trees, piece.clone(), deadline) {
            Ok(found) => found,
            Err(outcome) => {
                self.parts = Some(trees);
                return (piece, outcome);
            }
        };
        let language = expressions::language(trees.languages());
        let kind = Kind::Highlights(language);
        if !code.is_empty() && !queries.tried(kind) {
            queries.prepare(kind);
            self.parts = Some(trees);
            return (piece, Piece::Compiled);
        }
        let mut found = self.paint_parts(queries, &mut trees, &piece, deadline);
        let scripts = graphql.blocks.clone();
        if let Ok((painted, _)) = &mut found
            && let Some(outcome) =
                self.paint_in_scripts(queries, graphql, &piece, deadline, painted)
        {
            found = Err(outcome);
        }
        let mut captures = Vec::new();
        let stopped = code.iter().find_map(|code| {
            self.read_expression(queries, (code, language), 0, deadline, &mut captures)
        });
        let found = match stopped {
            Some(stopped) if found.is_ok() => Err(stopped),
            _ => found,
        };
        let tags = meeting(trees.tags.ranges(), &piece);
        let mut blocks = Vec::new();
        let outcome = match found {
            Ok((mut painted, mut defuns)) => {
                if !captures.is_empty() {
                    // In place of the colours HTML gives a value.
                    let code: Vec<_> = code.into_iter().map(|code| code.range).collect();
                    let html = filled(&piece, std::mem::take(&mut painted));
                    clip(html, piece.start, &between(&code, &piece), &mut painted);
                    let runs = paint(&self.text, piece.clone(), captures);
                    clip(runs, piece.start, &code, &mut painted);
                    // Kept, so that one that is code no longer, as when it grew past the limit, is
                    // painted again in all its lines; an edit reaches the whole of a short line itself.
                    let row = |at| self.text.offset_to_point(at).row;
                    blocks = code;
                    blocks
                        .retain(|code| code.len() >= MIN_PIECE || row(code.start) != row(code.end));
                }
                if !tags.is_empty() {
                    let mut captures = Vec::new();
                    for tag in tags {
                        paint_tag(&self.text, tag, 0, &mut captures);
                    }
                    let runs = paint(&self.text, piece.clone(), captures);
                    clip(runs, piece.start, tags, &mut painted);
                }
                // From its tag on, as it may be code no longer.
                blocks.extend(scripts);
                blocks.sort_unstable_by_key(|block| block.start);
                defuns.sort_by(|a, b| {
                    (a.range.start, b.range.end).cmp(&(b.range.start, a.range.end))
                });
                Piece::Done(filled(&piece, painted), blocks, Some(defuns))
            }
            Err(outcome) => outcome,
        };
        self.parts = Some(trees);
        (piece, outcome)
    }

    /// `piece` with the whole of what other grammars read inside the parts it meets: the expressions of the template, and the
    /// GraphQL in the scripts.
    fn code_in(
        &mut self,
        queries: &mut Queries,
        trees: &Trees,
        piece: Range<usize>,
        deadline: Instant,
    ) -> Result<(Range<usize>, Vec<Expression>, InScripts), Piece> {
        let (piece, code) = in_piece(&self.text, trees, piece);
        // Many of them cost their colours, not the document's.
        if self.spent.total() > self.limits.2 / 2 {
            return Ok((piece, Vec::new(), InScripts::default()));
        }
        let (piece, graphql) = self.in_scripts(queries, trees, piece, deadline)?;
        Ok((piece, code, graphql))
    }

    /// Adds the captures of the component in `ranges`, a fence's or a block's, as
    /// [`Self::highlight_nested`] does.
    pub(super) fn highlight_component(
        &mut self,
        queries: &Queries,
        ranges: &[tree_sitter::Range],
        at: &(Range<usize>, u8),
        deadline: Instant,
        captures: &mut Vec<Capture>,
    ) -> Option<Piece> {
        let (texts, holes) = texts(&self.text, ranges, Some((captures, at.1)));
        let language = expressions::language(texts.iter().map(|(_, language)| *language));
        let holes = meeting(&holes, &at.0);
        let mut code: Vec<_> = (holes.iter())
            .filter_map(|hole| expressions::of_hole(&self.text, hole))
            .collect();
        for part in texts {
            if part.1 == Language::Html {
                let Some(tree) = self.parse_nested(Language::Html, &part.0, deadline) else {
                    return (Instant::now() >= deadline).then_some(Piece::Stopped);
                };
                let inside = |value: &Range<usize>| {
                    let next = part.0.partition_point(|range| range.end_byte < value.end);
                    (part.0.get(next)).is_some_and(|range| range.start_byte <= value.start)
                };
                let values = expressions::values(&tree, &at.0);
                code.extend(
                    (values.iter().filter(|(_, value)| inside(value))).filter_map(
                        |(name, value)| expressions::of_directive(&self.text, name, value),
                    ),
                );
                let outcome = self.paint_text(queries, (&tree, &part), at, deadline, captures);
                if outcome.is_some() {
                    return outcome;
                }
                continue;
            }
            let outcome = self.highlight_text(queries, part, at, deadline, captures);
            if outcome.is_some() {
                return outcome;
            }
        }
        code.iter().find_map(|code| {
            // Over the HTML, whose capture of a value has the same span.
            self.read_expression(queries, (code, language), at.1 + 1, deadline, captures)
        })
    }
}

/// `piece` with all of each `{{ }}` and quoted value it meets, one that a part's tag cuts too, so that they are painted
/// whole, and the code in it, in order and apart.
fn in_piece(text: &Rope, trees: &Trees, piece: Range<usize>) -> (Range<usize>, Vec<Expression>) {
    let holes = meeting(trees.holes.ranges(), &piece);
    let holes = holes.iter().filter(|hole| hole.len() <= expressions::MOST);
    let tree = trees.tree(Language::Html);
    let values = tree.map_or_else(Vec::new, |tree| expressions::values(tree, &piece));
    let whole = expressions::whole(
        &piece,
        holes.clone().chain(values.iter().map(|(_, value)| value)),
    );
    // The tree reads on past a part's end; a value is the template's only if all of it is.
    let html = trees.ranges(Language::Html);
    let uncut = |value: &Range<usize>| {
        let next = html.partition_point(|range| range.end < value.end);
        html.get(next)
            .is_some_and(|range| range.start <= value.start)
    };
    let mut code: Vec<Expression> = holes
        .filter_map(|hole| expressions::of_hole(text, hole))
        .collect();
    code.extend(
        (values.iter().filter(|(_, value)| uncut(value)))
            .filter_map(|(name, value)| expressions::of_directive(text, name, value)),
    );
    code.sort_unstable_by_key(|code| code.range.start);
    (whole, code)
}

/// What the parts in `code` are read as, if oso reads it.
fn language(code: Code) -> Option<Language> {
    match code {
        Code::Html => Some(Language::Html),
        Code::JavaScript => Some(Language::JavaScript),
        Code::TypeScript => Some(Language::TypeScript),
        Code::Tsx => Some(Language::Tsx),
        Code::Css => Some(Language::Css),
        Code::Scss => Some(Language::Scss),
        Code::Other => None,
    }
}

/// The texts of the component in `ranges` of `text`, a fence's or a block's, each in the language of
/// its part, and each `{{ }}` in it; with its tags painted into `captures`, as of `layer`, if there are any
/// to add to.
pub(super) fn texts(
    text: &Rope,
    ranges: &[tree_sitter::Range],
    captures: Option<(&mut Vec<Capture>, u8)>,
) -> (Vec<NestedText>, Vec<Range<usize>>) {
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
    // One with a mark of the host's in it, as a quote's `> `, stays plain.
    let holes = read
        .holes
        .iter()
        .filter_map(|hole| match &in_text(hole)[..] {
            [one] if one.len() == hole.len() => Some(one.clone()),
            _ => None,
        });
    (texts, holes.collect())
}

/// The grammar's query that `code`, met in a piece, needs and that no document had compiled yet.
pub(super) fn untried(text: &Rope, code: &[NestedText], queries: &Queries) -> Option<Kind> {
    let untried = |language| {
        let kind = Kind::Highlights(language);
        (!queries.tried(kind)).then_some(kind)
    };
    code.iter().find_map(|(ranges, language)| match language {
        Language::Vue => {
            let texts = texts(text, ranges, None).0;
            let code = expressions::language(texts.iter().map(|(_, language)| *language));
            let html = texts
                .iter()
                .any(|(_, language)| *language == Language::Html);
            (texts.iter().map(|(_, language)| *language))
                .chain(html.then_some(code))
                .find_map(untried)
        }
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
