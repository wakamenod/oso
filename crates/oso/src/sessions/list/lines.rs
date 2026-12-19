//! What the lines of `*Spaces*` show (ADR 0131, ADR 0136): groups, sessions, spaces, their
//! repositories and worktrees.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data.

use std::ops::Range;
use std::path::PathBuf;

use super::Key;
use crate::sessions::spaces::SpaceId;

/// A group of the list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// Sessions in one state, by its rank in the taxonomy.
    State(u8),
    /// External sessions in no project of the tree.
    Other,
    /// A repository's worktrees with no session and no pull request, in a space.
    Quiet(SpaceId, PathBuf),
    Archived,
    /// The closed spaces (ADR 0136).
    ArchivedSpaces,
}

/// What a line of the list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Nothing: a blank row between groups, where no key acts (ADR 0140).
    Blank,
    Header(Group),
    Session(Key),
    /// An open space of the tree (ADR 0136).
    Space(SpaceId),
    /// A repository of a space of several, by the space and the repository's root.
    Repository(SpaceId, PathBuf),
    /// A worktree of the tree, by its space and directory: a main checkout two spaces show
    /// is a row of each.
    Worktree(SpaceId, PathBuf),
    /// A closed space, in `Archived spaces`.
    ClosedSpace(SpaceId),
}

/// The line of `lines`, the list made again, that shows what line `on` of `was` showed, if one
/// does: of a session's several lines, the same one, or the last it has now; of the blank rows,
/// which are all alike, the one above all stays so, and another is the one above the row that was
/// under it, else under the row that was above it.
pub fn same_line(was: &[Line], on: usize, lines: &[Line]) -> Option<usize> {
    let shown = was.get(on)?;
    if *shown == Line::Blank {
        let blank = |line: &usize| lines.get(*line) == Some(&Line::Blank);
        let Some(over) = on.checked_sub(1) else {
            return Some(0).filter(blank);
        };
        let under = || rows_of(lines, was.get(on + 1)?)?.start.checked_sub(1);
        let above = || Some(rows_of(lines, &was[over])?.end);
        return under().filter(blank).or_else(|| above().filter(blank));
    }
    let nth = was[..on].iter().rev().take_while(|line| *line == shown);
    let rows = rows_of(lines, shown)?;
    Some((rows.start + nth.count()).min(rows.end - 1))
}

/// The lines of `lines` that show `line`, which are together, if any does.
fn rows_of(lines: &[Line], line: &Line) -> Option<Range<usize>> {
    let start = lines.iter().position(|at| at == line)?;
    let rows = lines[start..].iter().take_while(|at| *at == line);
    Some(start..start + rows.count())
}

/// The line of `lines`, the list made again, that point goes to from line `on` of `was`: the
/// [`same_line`], else, from a blank row, the row that was under it or above it, else the line as
/// far down, or the last. A closed space's row goes to the heading of the closed ones, where no
/// key closes another (ADR 0136, "A chosen space is closed, as amended"). Only a blank row point
/// was on takes it, and not the one above all: no key acts there (ADR 0140).
pub fn point_line(was: &[Line], on: usize, lines: &[Line]) -> Option<usize> {
    let same = same_line(was, on, lines);
    if same.is_some_and(|line| line > 0) {
        return same;
    }
    let beside = || {
        was.get(on).filter(|shown| **shown == Line::Blank)?;
        let under = was.get(on + 1).and_then(|row| rows_of(lines, row));
        let above = || rows_of(lines, was.get(on.checked_sub(1)?)?);
        (under.map(|rows| rows.start)).or_else(|| above().map(|rows| rows.end - 1))
    };
    let closed = || match was.get(on) {
        Some(Line::Space(_)) => {
            rows_of(lines, &Line::Header(Group::ArchivedSpaces)).map(|rows| rows.start)
        }
        _ => None,
    };
    let last = lines.len().checked_sub(1)?;
    let line = (same.or_else(beside).or_else(closed)).unwrap_or(on.min(last));
    match lines[line] {
        Line::Blank => Some((line + 1).min(last)),
        _ => Some(line),
    }
}

#[cfg(test)]
mod tests {
    use super::{Group, Line, SpaceId, point_line};

    fn space(n: u8) -> Line {
        Line::Space(SpaceId::from_random([n; 16]))
    }

    #[test]
    fn point_stays_on_its_row_and_off_a_blank_one() {
        let lines = [Line::Blank, space(2), space(1)];
        let gone = Line::ClosedSpace(SpaceId::from_random([9; 16]));
        let was = [Line::Blank, space(1), gone.clone(), gone];
        assert_eq!(point_line(&was, 1, &lines), Some(2));
        assert_eq!(point_line(&was, 2, &lines), Some(2));
        assert_eq!(point_line(&was, 0, &lines), Some(1));
        assert_eq!(
            point_line(&was, 3, &lines),
            Some(2),
            "the last, not the first"
        );
        assert_eq!(
            point_line(&[], 0, &lines),
            Some(1),
            "the list's first showing"
        );
        assert_eq!(point_line(&was, 1, &[]), None);
    }

    #[test]
    fn a_closed_spaces_row_goes_to_the_closed_ones_heading_not_the_next_space() {
        let archived = Line::Header(Group::ArchivedSpaces);
        let was = [Line::Blank, space(1), space(2), space(3)];
        let mut lines = vec![Line::Blank, space(2), space(3), archived];
        assert_eq!(point_line(&was, 1, &lines), Some(3));
        // Open, its closed space's row is under it: the heading still.
        lines.push(Line::ClosedSpace(SpaceId::from_random([1; 16])));
        assert_eq!(point_line(&was, 1, &lines), Some(3));
        // Grouped by state, no space has a row, nor do the closed ones a heading.
        let by_state = [Line::Header(Group::Archived), Line::Header(Group::Other)];
        assert_eq!(point_line(&was, 1, &by_state), Some(1));
    }
}
