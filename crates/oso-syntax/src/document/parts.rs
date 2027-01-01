//! The trees of a document whose parts are in other languages (ADR 0367): one for each language, read
//! in the ranges its host gives, and what each piece is painted from. A Vue component is such parts
//! alone (`vue`), and so is a Blade template (`blade`, ADR 0372); a PHP file has them beside its own
//! tree, for the HTML around its code (`php`).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker. Nor on where a host's parts are, which `vue`, `blade` and `php` say.
//!
//! - A tree's positions are the file's, so an edit moves it as it moves any other, and only what it
//!   changed is parsed again. All ranges in a language are one tree.
//! - Parts in a language that a reader of oso's own reads line by line, as a style in SCSS, have no tree (`texts`).
//! - At most [`MOST_TREES`] trees, each with that part of a document's time limits. One that is too
//!   slow, to parse or to paint, leaves its own parts plain, and the others their colours.
//! - What a tree finds counts only in its own parts: an unclosed string in one script paints nothing
//!   of the template before the next.

use std::cell::Cell;
use std::ops::Range;
use std::time::{Duration, Instant};

use oso_core::rope::Rope;
use oso_core::syntax::{Defun, Highlight, Splice};
use tree_sitter::{InputEdit, ParseOptions, ParseState, Parser, Tree};

use super::blade::Template;
use super::highlight::{Piece, lines, run};
use super::line_reader::{self, Lines};
use super::nested::included;
use super::{Document, Parsed, Spent, Stopwatch, reader, until};
use crate::edit::point;
use crate::language::Language;
use crate::paint::{Capture, paint};
use crate::pending::Pending;
use crate::queries::{Defined, Kind, Queries};

mod texts;

use texts::Read;

/// The languages of a text's parts, with where each is.
pub(super) type Found = Vec<(Language, Vec<Range<usize>>)>;

/// What was painted, each range apart from the others.
pub(super) type Painted = Vec<(Range<usize>, Highlight)>;

/// The most trees beside each other: more languages than a component's own parts are in.
pub(super) const MOST_TREES: u32 = 4;

/// The parts in one language, and their tree.
struct Part {
    language: Language,
    parser: Parser,
    /// None before its first parse ends, and when it was too slow.
    tree: Option<Tree>,
    /// Its text, as of the newest split, mapped through the edits since.
    ranges: Pending,
    /// What reads it line by line, for a language with no grammar, and each part so read.
    reader: Option<Lines>,
    texts: Vec<Read>,
    too_slow: bool,
    /// The document's own, in tests.
    #[cfg(test)]
    pause_every: Option<u32>,
}

/// The trees of the parts.
pub(super) struct Trees {
    parts: Vec<Part>,
    /// The parts' own tags, as `ranges`; none in PHP.
    pub(super) tags: Pending,
    /// Each `{{ }}` of a component's template, with its braces, as `tags`.
    pub(super) holes: Pending,
    /// What is in a Blade template; its pieces are in `holes` too.
    pub(super) template: Template,
    /// The part a parse is at.
    at: usize,
    /// Whether a parse is at the parts, with the host's own tree done; never for a host with none.
    pub(super) beside: bool,
    /// What the edits in tags, the split and the parses changed since the trees were last current.
    pub(super) changed: Pending,
    /// Whether the ranges in a language are one text, in which what is defined may go from one to a later one, as a
    /// literate file's are. Else each is a text of its own.
    pub(super) joined: bool,
    /// The part that took longest in the newest piece, on the wall clock.
    longest: Option<(Duration, usize)>,
}

impl Trees {
    pub(super) fn new() -> Self {
        Self {
            parts: Vec::new(),
            tags: Pending::apart(),
            holes: Pending::apart(),
            template: Template::default(),
            at: 0,
            beside: false,
            changed: Pending::default(),
            joined: false,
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
            part.texts.retain_mut(|read| read.map(splices));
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
        self.changed
            .add(self.holes.ranges().iter().filter(touched).cloned());
        self.changed.map(splices);
        self.tags.map(splices);
        self.holes.map(splices);
        self.template.outline.splice(splices);
    }

    /// Takes `found` as the languages of `text` with the ranges of each, for a parse from the first,
    /// and `tags` as the parts' own tags.
    pub(super) fn set(&mut self, text: &Rope, found: Found, tags: Pending) {
        self.at = 0;
        self.changed
            .add(differences(self.tags.ranges(), tags.ranges()));
        self.tags = tags;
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
                    let reader = line_reader::of(language);
                    self.parts.push(Part {
                        language,
                        parser,
                        tree: None,
                        ranges: Pending::apart(),
                        too_slow: !fits && reader.is_none(),
                        reader,
                        texts: Vec::new(),
                        #[cfg(test)]
                        pause_every: None,
                    });
                    let last = self.parts.len() - 1;
                    &mut self.parts[last]
                }
            };
            if part.reader.is_some() {
                self.changed
                    .add(differences(part.ranges.ranges(), ranges.ranges()));
                self.changed.add(part.split_texts(text, ranges.ranges()));
                part.ranges = ranges;
                continue;
            }
            let changes = differences(part.ranges.ranges(), ranges.ranges());
            part.read_ends_again(text, &changes);
            self.changed.add(changes);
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

    /// Leaves the part at `at` plain for as long as there is one in its language.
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

    /// Where the parts in `language` are.
    pub(super) fn ranges(&self, language: Language) -> &[Range<usize>] {
        let part = self.parts.iter().find(|part| part.language == language);
        part.map_or(&[], |part| part.ranges.ranges())
    }

    /// The tree of the parts in `language`.
    pub(super) fn tree(&self, language: Language) -> Option<&Tree> {
        let part = self.parts.iter().find(|part| part.language == language);
        part.and_then(|part| part.tree.as_ref())
    }

    /// The languages of the parts.
    pub(super) fn languages(&self) -> impl Iterator<Item = Language> + '_ {
        self.parts.iter().map(|part| part.language)
    }

    /// Takes `holes` as the component's `{{ }}`, whose code is in another language than before if
    /// `anew`.
    pub(super) fn set_holes(&mut self, holes: Pending, anew: bool) {
        self.changed
            .add(differences(self.holes.ranges(), holes.ranges()));
        self.holes = holes;
        if anew {
            self.changed.add(self.holes.ranges().iter().cloned());
            let html = self.ranges(Language::Html).to_vec();
            self.changed.add(html);
        }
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
        self.texts.clear();
        self.parser.reset();
    }

    /// Has the next parse read again what stopped at the end of a range and goes on into one of `changes`, in order,
    /// where its new ranges differ: an unclosed comment takes in text that is a part only now, however far on.
    ///
    /// tree-sitter keeps a token unless a change is within what it read, and the gap before the change is not. So it
    /// is told of an edit that changes nothing, where the range ended.
    fn read_ends_again(&mut self, text: &Rope, changes: &[Range<usize>]) {
        let Some(tree) = &mut self.tree else {
            return;
        };
        for at in ends_before(self.ranges.ranges(), changes) {
            let position = point(text.offset_to_point(at));
            tree.edit(&InputEdit {
                start_byte: at,
                old_end_byte: at,
                new_end_byte: at,
                start_position: position,
                old_end_position: position,
                new_end_position: position,
            });
        }
    }

    /// Parses `text` in its ranges until `deadline`, going on from where the last call stopped.
    fn parse(&mut self, text: &Rope, deadline: Instant) -> Option<Tree> {
        let stopped = Cell::new(false);
        let progress = until::<ParseState>(deadline, &stopped);
        #[cfg(test)]
        let progress = super::pause_tests::or_every(self.pause_every, progress);
        let mut progress = progress;
        let mut read = reader(text, self.language.tail());
        let options = ParseOptions::new().progress_callback(&mut progress);
        self.parser
            .parse_with_options(&mut read, self.tree.as_ref(), Some(options))
    }
}

impl Document {
    /// Parses the parts of `trees`, from the one it is at, until `deadline`, timed by `watch`, going
    /// on after `spent`, and marks what changed as to highlight again. `None` once every tree is
    /// current, as for a parse.
    pub(super) fn read_parts(
        &mut self,
        mut spent: Spent,
        deadline: Instant,
        mut watch: Stopwatch,
    ) -> Option<Parsed> {
        let trees = self.parts.as_mut()?;
        while let Some(part) = trees.parts.get_mut(trees.at) {
            if !part.too_slow {
                let limit = match part.tree {
                    None => self.limits.0,
                    Some(_) => self.limits.1,
                } / MOST_TREES;
                #[cfg(test)]
                {
                    part.pause_every = self.pause_every;
                }
                let (parsed, read) = if part.reader.is_some() {
                    (None, part.read(&self.text, deadline, &mut trees.changed))
                } else {
                    (part.parse(&self.text, deadline), false)
                };
                match parsed {
                    None if read => {}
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

    /// What each tree of `trees` that `piece` meets paints of it, and its defuns; in no order.
    pub(super) fn paint_parts(
        &self,
        queries: &mut Queries,
        trees: &mut Trees,
        piece: &Range<usize>,
        deadline: Instant,
    ) -> Result<(Painted, Vec<Defun>), Piece> {
        trees.longest = None;
        let mut painted = Vec::new();
        let mut defuns = Vec::new();
        for (at, part) in trees.parts.iter().enumerate() {
            part.paint_texts(piece, &mut painted);
            let ranges = meeting(part.ranges.ranges(), piece);
            let Some(tree) = &part.tree else {
                continue;
            };
            // Between ranges that are one text, a definition may go on.
            if ranges.is_empty() && !trees.joined {
                continue;
            }
            // Compiled when first met, one a call, as a fence's are.
            let defined = Defined::of(part.language).map(Kind::Definitions);
            let mut kinds = [Some(Kind::Highlights(part.language)), defined]
                .into_iter()
                .flatten();
            if let Some(kind) = kinds.find(|&kind| !queries.tried(kind)) {
                queries.prepare(kind);
                return Err(Piece::Compiled);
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
                        .filter_map(|defun| within(defun, part.ranges.ranges(), trees.joined)),
                ),
                Err(outcome) => return Err(outcome),
            }
        }
        Ok((painted, defuns))
    }

    /// The newest piece was too slow, and took `took`: whether one language took most
    /// of it, whose parts are left plain now, so that the piece is done again without it.
    pub(super) fn leave_part_plain(&mut self, took: Duration) -> bool {
        let Some(trees) = &mut self.parts else {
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

/// Where each of `ranges` ends that stays to its end and has one of `changes` next, after a gap. Without the gap, or
/// with its end changed too, the change itself says what to read again: so an edit that turns all ranges into others
/// gives next to none.
fn ends_before(ranges: &[Range<usize>], changes: &[Range<usize>]) -> Vec<usize> {
    let mut found = Vec::new();
    let mut changed = 0;
    for change in changes {
        let next = ranges.partition_point(|range| range.start < change.start);
        let before = next.checked_sub(1).and_then(|at| ranges.get(at));
        if let Some(before) = before
            && changed < before.end
            && before.end < change.start
        {
            found.push(before.end);
        }
        changed = change.end;
    }
    found
}

/// Those of `ranges`, in order and apart, that meet `piece`.
pub(super) fn meeting<'a>(ranges: &'a [Range<usize>], piece: &Range<usize>) -> &'a [Range<usize>] {
    let first = ranges.partition_point(|range| range.end <= piece.start);
    let last = ranges.partition_point(|range| range.start < piece.end);
    ranges.get(first..last).unwrap_or(&[])
}

/// What of `piece` none of `ranges`, in order and apart, holds.
pub(super) fn between(ranges: &[Range<usize>], piece: &Range<usize>) -> Vec<Range<usize>> {
    let mut from = piece.start;
    let mut found = Vec::with_capacity(ranges.len() + 1);
    for range in ranges {
        found.push(from..range.start.max(from));
        from = range.end;
    }
    found.push(from..piece.end.max(from));
    found
}

/// Adds what `runs`, from `start` on, say in `ranges`, in order, to `painted`.
pub(super) fn clip(
    runs: Vec<(usize, Option<Highlight>)>,
    start: usize,
    ranges: &[Range<usize>],
    painted: &mut Painted,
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

/// The runs of `piece` with what `painted`, in it and apart but in any order, says, and plain elsewhere.
/// Of two that meet, which only a caller's mistake gives, the later one has what the first leaves.
pub(super) fn filled(
    piece: &Range<usize>,
    mut painted: Painted,
) -> Vec<(usize, Option<Highlight>)> {
    painted.sort_unstable_by_key(|(range, _)| range.start);
    let mut runs: Vec<(usize, Option<Highlight>)> = Vec::with_capacity(2 * painted.len() + 1);
    let mut at = piece.start;
    let mut add = |len: usize, class| match runs.last_mut() {
        Some((last, same)) if *same == class => *last += len,
        _ if len == 0 => {}
        _ => runs.push((len, class)),
    };
    for (range, class) in painted {
        debug_assert!(at <= range.start && range.end <= piece.end, "painted twice");
        let range = range.start.max(at)..range.end.min(piece.end);
        if range.is_empty() {
            continue;
        }
        add(range.start - at, None);
        add(range.len(), Some(class));
        at = range.end;
    }
    add(piece.end - at, None);
    runs
}

/// `defun` cut to the one of `ranges` its name is in, as an unclosed one runs on into the next part; or to the last if
/// they are `joined`.
fn within(mut defun: Defun, ranges: &[Range<usize>], joined: bool) -> Option<Defun> {
    let next = ranges.partition_point(|range| range.end <= defun.name.start);
    let part = ranges.get(next)?;
    let last = if joined { ranges.last()? } else { part };
    let first = if joined { ranges.first()? } else { part };
    defun.range = defun.range.start.max(first.start)..defun.range.end.min(last.end);
    let named = defun.range.start <= defun.name.start && defun.name.end <= defun.range.end;
    named.then_some(defun)
}

#[cfg(test)]
mod tests {
    use super::{differences, ends_before};

    /// [`ends_before`] with `old` ranges, each as its start and its end, and `new` ones.
    fn ends(old: &[(usize, usize)], new: &[(usize, usize)]) -> Vec<usize> {
        let ranges = |of: &[(usize, usize)]| of.iter().map(|&(start, end)| start..end).collect();
        let (old, new): (Vec<_>, Vec<_>) = (ranges(old), ranges(new));
        ends_before(&old, &differences(&old, &new))
    }

    #[test]
    fn only_ranges_that_stay_end_before_a_change() {
        // One more after a gap, two more, one in the middle, and one gone.
        assert_eq!(ends(&[(0, 2), (4, 6)], &[(0, 2), (4, 6), (8, 9)]), [6]);
        assert_eq!(ends(&[(0, 2)], &[(0, 2), (4, 6), (8, 9)]), [2]);
        assert_eq!(ends(&[(0, 2), (8, 9)], &[(0, 2), (4, 6), (8, 9)]), [2]);
        assert_eq!(ends(&[(0, 2), (4, 6)], &[(0, 2)]), [2]);
        // Longer, shorter, the first one, all gone, one of many, and many of one.
        let many: Vec<_> = (0..9).map(|at| (4 * at, 4 * at + 2)).collect();
        assert_eq!(ends(&[(0, 2)], &[(0, 5)]), []);
        assert_eq!(ends(&[(0, 5)], &[(0, 2)]), []);
        assert_eq!(ends(&[], &[(3, 5)]), []);
        assert_eq!(ends(&many, &[]), []);
        assert_eq!(ends(&many, &[(0, 40)]), []);
        assert_eq!(ends(&[(0, 40)], &many), []);
    }
}
