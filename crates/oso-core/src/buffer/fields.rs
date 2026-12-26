//! Fields: the only parts of an internal buffer's lines that take typing while it has them, as
//! a directory listing's names, and its links' targets, while they are edited (ADR 0134,
//! "Editing names").
//!
//! Must not depend on: `window`, `editor` or `command`.
//!
//! - A line's fields run from a column to a number of bytes before the line's end, so no edit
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
    /// The byte column each line's first field starts at.
    column: usize,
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
        let last = text.max_point().row;
        let lines = places
            .into_iter()
            .filter(|(line, ..)| *line <= last)
            .filter_map(|(line, name, target)| {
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
                    Some(tail) => (line, Line { tail, target: true }),
                    None => (
                        line,
                        Line {
                            tail: name_tail,
                            target: false,
                        },
                    ),
                })
            })
            .collect();
        Self {
            column,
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
            start + self.column.min(len)..start + len.saturating_sub(found.tail),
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
        (self.lines.keys())
            .filter_map(|line| {
                let (name, target) = self.fields(text, *line)?;
                let (was_name, was_target) = self.fields(&self.before, *line)?;
                let differs = |now: &Range<usize>, was: &Range<usize>| {
                    let now = text.slice(now.clone()).to_string();
                    (now != self.before.slice(was.clone()).to_string()).then_some(now)
                };
                let changed = Changed {
                    line: *line,
                    name: differs(&name, &was_name),
                    target: target
                        .zip(was_target)
                        .and_then(|(now, was)| differs(&now, &was)),
                };
                (changed.name.is_some() || changed.target.is_some()).then_some(changed)
            })
            .collect()
    }

    /// The replacements that give each changed field of `text` back its text from before, the
    /// later in a line first.
    pub(crate) fn restoring(&self, text: &Rope) -> Vec<(Range<usize>, String)> {
        let mut restoring = Vec::new();
        for changed in self.changed(text) {
            let (Some((name, target)), Some((was_name, was_target))) = (
                self.fields(text, changed.line),
                self.fields(&self.before, changed.line),
            ) else {
                continue;
            };
            let back = |was: Range<usize>| self.before.slice(was).to_string();
            if let (Some(_), Some(now), Some(was)) = (&changed.target, target, was_target) {
                restoring.push((now, back(was)));
            }
            if changed.name.is_some() {
                restoring.push((name, back(was_name)));
            }
        }
        restoring
    }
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
