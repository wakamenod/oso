//! A Vue component's trees (ADR 0367): one for each language its parts are in, read in the ranges
//! [`oso_core::vue`] gives, beside each other, with no main one; and what each piece is painted from.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - HTML alone does not do: it reads the `<` of `{{ a < b }}` as a tag, and a script that closes
//!   itself as one that holds the rest of the file.
//! - A tree's positions are the file's, so an edit moves it as it moves any other, and only what it
//!   changed is parsed again. All scripts in a language are one tree, and so are all styles.
//! - At most [`MOST_TREES`] trees, each with that part of a document's time limits. One that is too
//!   slow, to parse or to paint, leaves its own parts plain, and the others their colours.
//! - What a tree finds counts only in its own parts: an unclosed string in one script paints nothing
//!   of the template before the next. The parts' own tags are read here.
//! - In a fence or a block of Org the parts are read the same way, with no tree kept ([`texts`]).

use std::cell::Cell;
use std::ops::Range;
use std::time::{Duration, Instant};

use oso_core::rope::Rope;
use oso_core::syntax::{Defun, Highlight, Splice};
use oso_core::vue::{self, Code};
use tree_sitter::{InputEdit, ParseOptions, ParseState, Parser, Tree};

use super::highlight::{Piece, lines, run};
use super::nested::{NestedText, included};
use super::{Document, Parsed, Spent, Stopwatch, reader, until};
use crate::language::Language;
use crate::paint::{Capture, paint};
use crate::pending::Pending;
use crate::queries::{Defined, Kind, Queries};

/// The most trees a component has: more languages than a component's own parts are in.
const MOST_TREES: u32 = 4;

/// The parts of a component in one language, and their tree.
struct Part {
    language: Language,
    parser: Parser,
    /// None before its first parse ends, and when it was too slow.
    tree: Option<Tree>,
    /// Its text, as of the newest split, mapped through the edits since.
    ranges: Pending,
    too_slow: bool,
}

/// A component's trees.
pub(super) struct Trees {
    parts: Vec<Part>,
    /// The tags of the scripts and styles, as `ranges`.
    tags: Pending,
    /// The part a parse is at.
    at: usize,
    /// What the edits in tags, the split and the parses changed since the trees were last current.
    changed: Pending,
    /// The part that took longest in the newest piece, on the wall clock.
    longest: Option<(Duration, usize)>,
}

impl Trees {
    fn new() -> Self {
        Self {
            parts: Vec::new(),
            tags: Pending::apart(),
            at: 0,
            changed: Pending::default(),
            longest: None,
        }
    }

    /// Follows a batch of edits, `edits` as tree-sitter takes them and `splices` as they came.
    pub(super) fn edit(&mut self, edits: &[InputEdit], splices: &[Splice]) {
        for part in &mut self.parts {
            if let Some(tree) = &mut part.tree {
                edits.iter().for_each(|edit| tree.edit(edit));
            }
            part.ranges.map(splices);
        }
        // An edit in a tag may change how the rest of it reads, and no tree says so.
        let touched = |tag: &&Range<usize>| {
            let next = splices.partition_point(|splice| splice.start + splice.old_len < tag.start);
            splices
                .get(next)
                .is_some_and(|splice| splice.start <= tag.end)
        };
        self.changed
            .add(self.tags.ranges().iter().filter(touched).cloned());
        self.changed.map(splices);
        self.tags.map(splices);
    }

    /// Finds the parts of `text`, for a parse from the first.
    fn split(&mut self, text: &Rope) {
        let whole: String = text.chunks().collect();
        let read = vue::read(&whole);
        drop(whole);
        self.at = 0;
        let mut tags = Pending::apart();
        tags.add(read.tags);
        self.changed
            .add(differences(self.tags.ranges(), tags.ranges()));
        self.tags = tags;
        let mut found: Vec<(Language, Vec<Range<usize>>)> = Vec::new();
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
        self.parts.retain(|part| {
            let stays = found.iter().any(|(language, _)| *language == part.language);
            if !stays {
                self.changed.add(part.ranges.ranges().iter().cloned());
            }
            stays
        });
        for (language, texts) in found {
            let mut ranges = Pending::apart();
            ranges.add(texts);
            let at = self.parts.iter().position(|part| part.language == language);
            let part = match at {
                Some(at) => &mut self.parts[at],
                None => {
                    let mut parser = Parser::new();
                    // One that does not fit is as one too slow.
                    let fits = language
                        .grammar()
                        .is_some_and(|grammar| parser.set_language(&grammar).is_ok());
                    self.parts.push(Part {
                        language,
                        parser,
                        tree: None,
                        ranges: Pending::apart(),
                        too_slow: !fits,
                    });
                    let last = self.parts.len() - 1;
                    &mut self.parts[last]
                }
            };
            self.changed
                .add(differences(part.ranges.ranges(), ranges.ranges()));
            let points: Vec<_> = (ranges.ranges().iter())
                .flat_map(|range| included(text, range.clone()))
                .collect();
            part.ranges = ranges;
            part.parser.reset();
            if part.parser.set_included_ranges(&points).is_err() {
                part.give_up();
            }
        }
    }

    /// Leaves the part at `at` plain for as long as the component has one in its language.
    fn give_up(&mut self, at: usize) -> Vec<Range<usize>> {
        let part = &mut self.parts[at];
        part.give_up();
        part.ranges.ranges().to_vec()
    }

    /// The tree that holds the byte `offset`, and its language.
    pub(super) fn tree_at(&self, offset: usize) -> Option<(Language, &Tree)> {
        let holds = |part: &&Part| {
            let ranges = part.ranges.ranges();
            let next = ranges.partition_point(|range| range.end <= offset);
            ranges.get(next).is_some_and(|range| range.start <= offset)
        };
        let part = self.parts.iter().find(holds)?;
        Some((part.language, part.tree.as_ref()?))
    }

    /// Each part's tree, with its language.
    #[cfg(test)]
    pub(super) fn trees(&self) -> impl Iterator<Item = (Language, Option<&Tree>)> {
        self.parts
            .iter()
            .map(|part| (part.language, part.tree.as_ref()))
    }
}

impl Part {
    fn give_up(&mut self) {
        self.too_slow = true;
        self.tree = None;
        self.parser.reset();
    }

    /// Parses `text` in its ranges until `deadline`, going on from where the last call stopped.
    fn parse(&mut self, text: &Rope, deadline: Instant) -> Option<Tree> {
        let stopped = Cell::new(false);
        let mut progress = until::<ParseState>(deadline, &stopped);
        let mut read = reader(text, self.language.tail());
        let options = ParseOptions::new().progress_callback(&mut progress);
        self.parser
            .parse_with_options(&mut read, self.tree.as_ref(), Some(options))
    }
}

impl Document {
    /// Splits a component and parses each language's parts until `deadline`, timed by `watch`,
    /// started now, and marks what changed as to highlight again. `None` once every tree is
    /// current, as for a parse.
    pub(super) fn read_vue(&mut self, deadline: Instant, mut watch: Stopwatch) -> Option<Parsed> {
        let first = self.vue.is_none();
        let trees = self.vue.get_or_insert_with(Trees::new);
        if first {
            self.pending.all(self.highlights.len());
        }
        let mut spent = match self.running.take() {
            Some((_, spent)) => spent,
            None => {
                trees.split(&self.text);
                Spent::default()
            }
        };
        while let Some(part) = trees.parts.get_mut(trees.at) {
            if !part.too_slow {
                let limit = match part.tree {
                    None => self.limits.0,
                    Some(_) => self.limits.1,
                } / MOST_TREES;
                match part.parse(&self.text, deadline) {
                    Some(tree) => {
                        match &part.tree {
                            Some(old) => trees.changed.add(
                                old.changed_ranges(&tree)
                                    .map(|range| range.start_byte..range.end_byte),
                            ),
                            None => trees.changed.add(part.ranges.ranges().iter().cloned()),
                        }
                        part.tree = Some(tree);
                    }
                    None => {
                        spent.add(&watch);
                        if spent.total() < limit {
                            self.running = Some((limit, spent));
                            return Some(Parsed::Paused);
                        }
                        let plain = trees.give_up(trees.at);
                        trees.changed.add(plain);
                    }
                }
            }
            trees.at += 1;
            spent = Spent::default();
            watch = watch.again();
        }
        let mut changed = Pending::default();
        changed.add(
            trees
                .changed
                .ranges()
                .iter()
                .map(|range| lines(&self.text, range.clone(), self.max_piece)),
        );
        trees.changed.clear();
        match &self.waiting {
            // Edits that cannot be mapped: the next parse starts from nothing.
            Some((None, _)) => {}
            Some((Some(batch), _)) => {
                changed.map(batch);
                self.pending.add(changed.ranges().iter().cloned());
            }
            None => self.pending.add(changed.ranges().iter().cloned()),
        }
        self.current = true;
        None
    }

    /// Highlights `piece` of a component from each tree it meets, and finds its defuns.
    pub(super) fn highlight_vue(
        &mut self,
        queries: &mut Queries,
        piece: Range<usize>,
        deadline: Instant,
    ) -> (Range<usize>, Piece) {
        // Never: it is called only for a component's trees.
        let Some(mut trees) = self.vue.take() else {
            return (piece, Piece::Limit);
        };
        let outcome = self.paint_parts(queries, &mut trees, &piece, deadline);
        self.vue = Some(trees);
        (piece, outcome)
    }

    fn paint_parts(
        &self,
        queries: &mut Queries,
        trees: &mut Trees,
        piece: &Range<usize>,
        deadline: Instant,
    ) -> Piece {
        trees.longest = None;
        let mut painted = Vec::new();
        let mut defuns = Vec::new();
        for (at, part) in trees.parts.iter().enumerate() {
            let ranges = meeting(part.ranges.ranges(), piece);
            let (Some(tree), false) = (&part.tree, ranges.is_empty()) else {
                continue;
            };
            // Compiled when first met, one a call, as a fence's are.
            let defined = Defined::of(part.language).map(Kind::Definitions);
            let mut kinds = [Some(Kind::Highlights(part.language)), defined]
                .into_iter()
                .flatten();
            if let Some(kind) = kinds.find(|&kind| !queries.tried(kind)) {
                queries.prepare(kind);
                return Piece::Compiled;
            }
            let Some(prepared) = queries.get(Kind::Highlights(part.language)) else {
                continue;
            };
            let started = Instant::now();
            let mut captures = Vec::new();
            let outcome = run(
                &prepared.query,
                tree,
                &self.text,
                piece.clone(),
                deadline,
                |node, pattern, index| {
                    let class = prepared.classes.get(index as usize).copied().flatten();
                    if class.is_some() || prepared.plain == Some(index) {
                        captures.push(Capture {
                            range: node.byte_range(),
                            layer: 0,
                            pattern,
                            class,
                        });
                    }
                },
            );
            let found = match outcome {
                None => {
                    let runs = paint(&self.text, piece.clone(), captures);
                    clip(runs, piece.start, ranges, &mut painted);
                    self.find_defuns(part.language, queries, tree, piece.clone(), deadline)
                }
                // Past the match limit: this language's part of the piece stays plain.
                Some(Piece::Limit) => Ok(None),
                Some(outcome) => Err(outcome),
            };
            let took = started.elapsed();
            if trees.longest.is_none_or(|(most, _)| took > most) {
                trees.longest = Some((took, at));
            }
            match found {
                Ok(found) => defuns.extend(
                    (found.into_iter().flatten())
                        .filter_map(|defun| within(defun, part.ranges.ranges())),
                ),
                Err(outcome) => return outcome,
            }
        }
        let tags = meeting(trees.tags.ranges(), piece);
        if !tags.is_empty() {
            let mut captures = Vec::new();
            for tag in tags {
                paint_tag(&self.text, tag, 0, &mut captures);
            }
            let runs = paint(&self.text, piece.clone(), captures);
            clip(runs, piece.start, tags, &mut painted);
        }
        painted.sort_unstable_by_key(|(range, _)| range.start);
        defuns.sort_by(|a, b| (a.range.start, b.range.end).cmp(&(b.range.start, a.range.end)));
        Piece::Done(filled(piece, painted), Vec::new(), Some(defuns))
    }

    /// The newest piece of a component was too slow, and took `took`: whether one language took most
    /// of it, whose parts are left plain now, so that the piece is done again without it.
    pub(super) fn leave_part_plain(&mut self, took: Duration) -> bool {
        let Some(trees) = &mut self.vue else {
            return false;
        };
        match trees.longest.take() {
            Some((ran, at)) if ran >= took / 2 => {
                let plain = trees.give_up(at);
                self.pending.add(plain);
                true
            }
            _ => false,
        }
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

/// Where exactly one of `a` and `b` is, each in order and apart.
fn differences(a: &[Range<usize>], b: &[Range<usize>]) -> Vec<Range<usize>> {
    let ends = |ranges: &[Range<usize>], which: bool| -> Vec<(usize, bool)> {
        ranges
            .iter()
            .flat_map(|range| [(range.start, which), (range.end, which)])
            .collect()
    };
    let mut turns = ends(a, false);
    turns.extend(ends(b, true));
    turns.sort_unstable_by_key(|(at, _)| *at);
    let (mut in_a, mut in_b, mut from) = (false, false, 0);
    let mut found = Vec::new();
    for (at, which) in turns {
        if in_a != in_b && from < at {
            found.push(from..at);
        }
        from = at;
        if which {
            in_b = !in_b;
        } else {
            in_a = !in_a;
        }
    }
    found
}

/// Those of `ranges`, in order and apart, that meet `piece`.
fn meeting<'a>(ranges: &'a [Range<usize>], piece: &Range<usize>) -> &'a [Range<usize>] {
    let first = ranges.partition_point(|range| range.end <= piece.start);
    let last = ranges.partition_point(|range| range.start < piece.end);
    ranges.get(first..last).unwrap_or(&[])
}

/// Adds what `runs`, from `start` on, say in `ranges`, in order, to `painted`.
fn clip(
    runs: Vec<(usize, Option<Highlight>)>,
    start: usize,
    ranges: &[Range<usize>],
    painted: &mut Vec<(Range<usize>, Highlight)>,
) {
    let (mut at, mut next) = (start, 0);
    for (len, class) in runs {
        let run = at..at + len;
        at = run.end;
        while ranges.get(next).is_some_and(|range| range.end <= run.start) {
            next += 1;
        }
        let Some(class) = class else {
            continue;
        };
        for range in &ranges[next..] {
            if range.start >= run.end {
                break;
            }
            let part = run.start.max(range.start)..run.end.min(range.end);
            if !part.is_empty() {
                painted.push((part, class));
            }
        }
    }
}

/// The runs of `piece` with what `painted`, in order and apart, says, and plain elsewhere.
fn filled(
    piece: &Range<usize>,
    painted: Vec<(Range<usize>, Highlight)>,
) -> Vec<(usize, Option<Highlight>)> {
    let mut runs: Vec<(usize, Option<Highlight>)> = Vec::with_capacity(2 * painted.len() + 1);
    let mut at = piece.start;
    let mut add = |len: usize, class| match runs.last_mut() {
        Some((last, same)) if *same == class => *last += len,
        _ if len == 0 => {}
        _ => runs.push((len, class)),
    };
    for (range, class) in painted {
        add(range.start - at, None);
        add(range.len(), Some(class));
        at = range.end;
    }
    add(piece.end - at, None);
    runs
}

/// `defun` cut to the one of `ranges` its name is in: an unclosed one runs on into the next part.
fn within(mut defun: Defun, ranges: &[Range<usize>]) -> Option<Defun> {
    let next = ranges.partition_point(|range| range.end <= defun.name.start);
    let part = ranges.get(next)?;
    defun.range = defun.range.start.max(part.start)..defun.range.end.min(part.end);
    let named = defun.range.start <= defun.name.start && defun.name.end <= defun.range.end;
    named.then_some(defun)
}
