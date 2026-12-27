//! Fields: the only parts of an internal buffer's lines that take typing while it has them, as
//! a directory listing's names, and its links' targets, while they are edited (ADR 0134,
//! "Editing names").
//!
//! Must not depend on: `window`, `editor` or `command`.
//!
//! - A line's fields run from its own column to a number of bytes before its end, so no edit
//!   inside one moves another line's, and finding the ones an edit is in costs O(log n).
//! - A link's line has two: its name, then its target after [`ARROW`], which is in neither. The
//!   arrow is the only one in the two fields' stretch, and stays so: an edit that would make a
//!   second is refused, so the name always ends where it begins.
//! - An edit outside every field, across two, or that puts in a line break is refused whole, so
//!   the lines stay the ones the host knows by number. Undo replays only such edits, as the
//!   history is cleared when fields come and go.
//! - The text from before the first edit is kept, an O(1) clone, so that what changed can be
//!   told and taken back field by field.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use super::{Buffer, Replacement};
use crate::rope::Rope;

/// What parts a link's name from its target on its line.
pub(crate) const ARROW: &str = " -> ";

/// A line that has fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line {
    /// The byte column its first field starts at.
    column: usize,
    /// How many bytes at its end are in no field.
    tail: usize,
    /// Whether its target, after [`ARROW`], is a field too.
    target: bool,
}

/// What a field's line holds: its name, and its target if that is a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Changed {
    pub(crate) line: usize,
    /// The name now, if it is not what it was.
    pub(crate) name: Option<String>,
    /// The target now, if it is a field and not what it was.
    pub(crate) target: Option<String>,
}

/// The fields of a buffer, and its text when they came.
#[derive(Clone, Debug)]
pub(crate) struct Fields {
    /// Each line with fields.
    lines: BTreeMap<usize, Line>,
    /// The text when the fields came.
    before: Rope,
}

/// A field's place in a line: `(line, name's bytes, target's bytes if it is a field)`.
pub(crate) type Place = (usize, usize, Option<usize>);

impl Fields {
    /// Fields from `column` on each line of `places`: its name, of the bytes given, and its
    /// target of the bytes given right after [`ARROW`]. A line too short for its fields has
    /// none, and a target without the arrow alone before it is no field.
    pub(crate) fn new(text: &Rope, column: usize, places: impl IntoIterator<Item = Place>) -> Self {
        Self::at_columns(text, places.into_iter().map(|place| (column, place)))
    }

    /// The same, each line's fields from a column of its own.
    pub(crate) fn at_columns(
        text: &Rope,
        places: impl IntoIterator<Item = (usize, Place)>,
    ) -> Self {
        let last = text.max_point().row;
        let lines = places
            .into_iter()
            .filter(|(_, (line, ..))| *line <= last)
            .filter_map(|(column, (line, name, target))| {
                let rest = text.line_len(line).checked_sub(column)?;
                let name_tail = rest.checked_sub(name)?;
                let target_tail = target.and_then(|target| {
                    let tail = name_tail.checked_sub(ARROW.len() + target)?;
                    let start = text.line_start(line) + column;
                    let stretch = text.slice(start..start + rest - tail).to_string();
                    let alone = stretch.get(name..name + ARROW.len()) == Some(ARROW)
                        && stretch.matches(ARROW).count() == 1;
                    alone.then_some(tail)
                });
                Some(match target_tail {
                    Some(tail) => (
                        line,
                        Line {
                            column,
                            tail,
                            target: true,
                        },
                    ),
                    None => (
                        line,
                        Line {
                            column,
                            tail: name_tail,
                            target: false,
                        },
                    ),
                })
            })
            .collect();
        Self {
            lines,
            before: text.clone(),
        }
    }

    /// The stretch of `line` in `text` its fields and the arrow take, if it has fields.
    fn stretch(&self, text: &Rope, line: usize) -> Option<(Range<usize>, Line)> {
        let found = *self.lines.get(&line)?;
        let start = text.line_start(line);
        let len = text.line_len(line);
        Some((
            start + found.column.min(len)..start + len.saturating_sub(found.tail),
            found,
        ))
    }

    /// The name's field of `line` in `text`, and its target's if that is one.
    fn fields(&self, text: &Rope, line: usize) -> Option<(Range<usize>, Option<Range<usize>>)> {
        let (stretch, found) = self.stretch(text, line)?;
        if !found.target {
            return Some((stretch, None));
        }
        let words = text.slice(stretch.clone()).to_string();
        let arrow = stretch.start + words.find(ARROW)?;
        Some((stretch.start..arrow, Some(arrow + ARROW.len()..stretch.end)))
    }

    /// Whether all of `range` of `text` is in one field. O(log n).
    pub(crate) fn contain(&self, text: &Rope, range: &Range<usize>) -> bool {
        self.inside(text, range, "").is_some()
    }

    /// The parts of `ranges` of `text`, ascending and apart, that are in a field, ascending
    /// and apart, as a line break or an arrow parts any two fields.
    pub(crate) fn parts_of(&self, text: &Rope, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
        let mut parts = Vec::new();
        let mut at = 0;
        for line in self.lines.keys() {
            let Some((name, target)) = self.fields(text, *line) else {
                continue;
            };
            for field in std::iter::once(name).chain(target) {
                while ranges.get(at).is_some_and(|range| range.end < field.start) {
                    at += 1;
                }
                let touching = ranges[at..]
                    .iter()
                    .take_while(|range| range.start <= field.end);
                parts.extend(
                    touching.map(|range| range.start.max(field.start)..range.end.min(field.end)),
                );
            }
        }
        parts
    }

    /// The place in a field of `offset`'s line in `text` that is nearest to it, if the line has
    /// one: past a name and before its target, the name's end.
    pub(crate) fn nearest(&self, text: &Rope, offset: usize) -> Option<usize> {
        let (name, target) = self.fields(text, text.offset_to_point(offset).row)?;
        Some(match target {
            Some(target) if offset >= target.start => offset.min(target.end),
            _ => offset.clamp(name.start, name.end),
        })
    }

    /// The line of the field replacing `range` of `text` with `with` stays inside, putting in no
    /// line break, and whether that line has a target.
    fn inside(&self, text: &Rope, range: &Range<usize>, with: &str) -> Option<(usize, bool)> {
        if with.contains(['\n', '\r']) {
            return None;
        }
        let line = text.offset_to_point(range.start).row;
        let (name, target) = self.fields(text, line)?;
        let inside = |field: &Range<usize>| field.start <= range.start && range.end <= field.end;
        (inside(&name) || target.as_ref().is_some_and(inside)).then_some((line, target.is_some()))
    }

    /// Whether `edits` of `text`, ascending and apart, each stay inside one field, put in no
    /// line break, and leave each link's line one arrow, all of a line's edits taken together.
    pub(crate) fn hold(&self, text: &Rope, edits: &[(Range<usize>, &str)]) -> bool {
        let mut links: BTreeMap<usize, Vec<(Range<usize>, &str)>> = BTreeMap::new();
        for (range, with) in edits {
            match self.inside(text, range, with) {
                None => return false,
                Some((line, true)) => links.entry(line).or_default().push((range.clone(), with)),
                Some((_, false)) => {}
            }
        }
        links.into_iter().all(|(line, mut edits)| {
            let Some((stretch, _)) = self.stretch(text, line) else {
                return false;
            };
            edits.sort_by_key(|(range, _)| range.start);
            let mut words = String::new();
            let mut at = stretch.start;
            for (range, with) in edits {
                if range.start < at {
                    return false;
                }
                words.push_str(&text.slice(at..range.start).to_string());
                words.push_str(with);
                at = range.end;
            }
            words.push_str(&text.slice(at..stretch.end).to_string());
            // The arrow stays the only one: the name ends where it begins.
            words.matches(ARROW).count() == 1
        })
    }

    /// Whether replacing `range` of `text` with `with` alone holds, as [`Fields::hold`] says.
    #[cfg(test)]
    pub(crate) fn holds(&self, text: &Rope, range: &Range<usize>, with: &str) -> bool {
        self.hold(text, &[(range.clone(), with)])
    }

    /// Each line whose name or target is not what it was, with what it is now.
    pub(crate) fn changed(&self, text: &Rope) -> Vec<Changed> {
        (self.differences(text).into_iter())
            .map(|difference| difference.changed)
            .collect()
    }

    /// The replacements that give each changed field of `text` back its text from before, the
    /// later in a line first.
    pub(crate) fn restoring(&self, text: &Rope) -> Vec<(Range<usize>, String)> {
        (self.differences(text).into_iter())
            .flat_map(|difference| difference.back)
            .collect()
    }

    /// Each line that is not what it was, in one pass over both texts: O(n), with one seek for a
    /// line that differs.
    pub(crate) fn differences(&self, text: &Rope) -> Vec<Difference> {
        let mut both = text.lines().zip(self.before.lines());
        let mut next = 0;
        let mut differences = Vec::new();
        for (&line, found) in &self.lines {
            // An edit adds and takes away no line, so a line is the same one in both.
            let Some((now, was)) = both.nth(line - next) else {
                break;
            };
            next = line + 1;
            if now != was {
                let start = text.line_start(line);
                differences.extend(found.difference((line, start), &now, &was));
            }
        }
        differences
    }

    /// Whether `line` of `text` has fields and one is not what it was. O(log n), and linear in the
    /// line.
    pub(crate) fn line_differs(&self, text: &Rope, line: usize) -> bool {
        let read = |text: &Rope| {
            let start = text.line_start(line);
            text.slice(start..start + text.line_len(line)).to_string()
        };
        self.lines.get(&line).is_some_and(|found| {
            let (now, was) = (read(text), read(&self.before));
            now != was && found.difference((line, 0), &now, &was).is_some()
        })
    }
}

/// A line whose name or target is not what it was.
pub(crate) struct Difference {
    pub(crate) changed: Changed,
    /// The replacements that give it its text from before, the later first. Each takes the place
    /// only of what differs, so the rest of a field keeps its faces.
    pub(crate) back: Vec<(Range<usize>, String)>,
}

impl Line {
    /// The name's field in the line's text `words`, and its target's if that is one.
    fn parts(self, words: &str) -> Option<(Range<usize>, Option<Range<usize>>)> {
        let stretch = self.column..words.len().checked_sub(self.tail)?;
        let inside = words.get(stretch.clone())?;
        if !self.target {
            return Some((stretch, None));
        }
        let arrow = stretch.start + inside.find(ARROW)?;
        Some((stretch.start..arrow, Some(arrow + ARROW.len()..stretch.end)))
    }

    /// How the line `line`, which starts at `start` and reads `now`, differs from `was`.
    fn difference(self, (line, start): (usize, usize), now: &str, was: &str) -> Option<Difference> {
        let (name, target) = self.parts(now)?;
        let (was_name, was_target) = self.parts(was)?;
        let mut back = Vec::new();
        let mut differs = |at: Range<usize>, before: Range<usize>| {
            let (reads, before) = (&now[at.clone()], &was[before]);
            (reads != before).then(|| {
                back.push(differing(start + at.start, reads, before));
                reads.to_owned()
            })
        };
        let target = (target.zip(was_target)).and_then(|(at, before)| differs(at, before));
        let name = differs(name, was_name);
        let changed = Changed { line, name, target };
        (!back.is_empty()).then_some(Difference { changed, back })
    }
}

/// The replacement that makes `now`, which starts at `start`, read `was`: of what is between the
/// characters they begin and end with alike.
pub(crate) fn differing(start: usize, now: &str, was: &str) -> (Range<usize>, String) {
    let alike = |(now, was): &(char, char)| now == was;
    let bytes = |(now, _): (char, char)| now.len_utf8();
    let head: usize = (now.chars().zip(was.chars()))
        .take_while(alike)
        .map(bytes)
        .sum();
    let (now, was) = (&now[head..], &was[head..]);
    let tail: usize = (now.chars().rev().zip(was.chars().rev()))
        .take_while(alike)
        .map(bytes)
        .sum();
    let start = start + head;
    (
        start..start + now.len() - tail,
        was[..was.len() - tail].to_owned(),
    )
}

impl Buffer {
    /// Whether it has fields: the only parts of it that take typing (ADR 0134, "Editing
    /// names").
    pub fn has_fields(&self) -> bool {
        self.fields.is_some()
    }

    /// Gives it `fields`, or takes them away, its undo history cleared either way.
    pub(crate) fn set_fields(&mut self, fields: Option<Fields>) {
        self.fields = fields.map(Arc::new);
        self.history.clear();
    }

    pub(crate) fn fields(&self) -> Option<&Fields> {
        self.fields.as_deref()
    }

    /// Its fields, shared, for a search on another thread to keep to.
    pub(crate) fn shared_fields(&self) -> Option<Arc<Fields>> {
        self.fields.clone()
    }

    /// Whether every one of `edits` stays inside one of its fields, if it has any.
    pub(super) fn edits_in_fields(&self, edits: &[Replacement<'_>]) -> bool {
        let Some(fields) = &self.fields else {
            return true;
        };
        let edits: Vec<(Range<usize>, &str)> = (edits.iter())
            .map(|edit| (edit.range.clone(), edit.text))
            .collect();
        fields.hold(&self.text, &edits)
    }
}

#[cfg(test)]
mod tests;
