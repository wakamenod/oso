//! The choices of a question (ADR 0182, "Questions"): a title of oso's on the band that says the
//! keys, then a row an option, its number tying it to the block, scrolled around the mark.
//!
//! Must not depend on: the app or the UI; plain functions over the questions, the width and the
//! rows there are.
//!
//! - The title is oso's words alone, its keys on chips, dim while an answer would be refused.
//!   Where they do not fit a row, they take fewer words, then more rows: none is left out.
//! - An option's row starts with oso's: the mark, its number and, of a question that takes
//!   several, whether it is marked. Claude's label and the first line of its description are
//!   after them, on one line, what would break or turn it escaped, a mark that would join oso's
//!   and a start that reads as oso's mark or box on `◌`, and cut to the row.
//! - Under [`NARROWEST`] cells the title names no key, and the choices take no answer.

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::fmt::Write as _;

use oso_core::display_map::text_clusters;
use oso_core::minibuffer::{CUT, cells_of, cut_to};

use super::body::{BASE, joins};
use super::line::{MARGIN, NARROWEST, Pieces, cells, chip_rows};
use super::questions::{Mark, Questions};
use super::title::{GAP, cut};
use crate::sessions::native::render::{Face, Rendered};

/// What the choices say, beside the questions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Says {
    /// An answer would be taken now: the wait is over, no macro runs, and oso's window is in
    /// front.
    pub answers: bool,
    /// The answer input holds text.
    pub text: bool,
}

/// The choices as text and faces, their rows apart by a line break.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub shown: Rendered,
    pub rows: usize,
    /// The index of the first option that shows, and how many show.
    pub top: usize,
    pub shows: usize,
    /// The row of the option the mark is on, if it shows.
    pub marked: Option<usize>,
    /// They take an answer: the window is wide enough.
    pub takes: bool,
}

/// What stands before the option the mark is on, in oso's face: the app paints that row.
pub const MARK: &str = "›";

/// A key on the title: the key, what it does, and that in fewer words.
type Key = (&'static str, &'static str, &'static str);

const DECLINE: Key = ("C-c C-k", "declines", "declines");
/// The most bytes of Claude's text a row holds a cell of, a character's and the marks on it: a
/// backstop for marks that take no cell, as the row stops where its cells are full.
const MOST_BYTES_A_CELL: usize = 16;
/// The most that says how many options are out of view, as there are at most 9.
const MOST_SCROLLED: &str = "↑8 ↓8";

/// The keys that act on `questions` now, but for `C-c C-k`.
fn keys(questions: &Questions, says: Says) -> Vec<Key> {
    let multi = questions.current().is_some_and(|asked| asked.multi);
    match (questions.mark(), multi, says.text) {
        (Mark::Input, true, _) if questions.marked_count() > 0 => vec![(
            "C-c C-c",
            "answers in your words, not those marked",
            "answers",
        )],
        (Mark::Input, ..) => vec![("C-c C-c", "answers in your words", "answers")],
        (Mark::Option(_), false, false) => vec![("RET", "takes, or type your own answer", "takes")],
        (Mark::Option(_), false, true) => vec![("RET", "takes it, not your words", "takes")],
        (Mark::Option(_), true, text) => vec![
            ("TAB", "marks", "marks"),
            match text {
                false => (
                    "RET",
                    "gives those marked, or type your own answer",
                    "gives",
                ),
                true => ("RET", "gives those marked, not your words", "gives"),
            },
        ],
    }
}

/// The choices of `questions`' question answered now, `width` cells wide and at most `room` rows
/// tall but for the title and one option, the list from option `top` on unless the mark is
/// elsewhere.
pub fn choices(
    questions: &Questions,
    says: Says,
    top: usize,
    width: usize,
    room: usize,
) -> Choices {
    let takes = width >= NARROWEST;
    let margin = if takes { MARGIN } else { 0 };
    let inner = width.saturating_sub(2 * margin);
    let options = questions
        .current()
        .map_or(&[][..], |asked| &asked.options[..]);
    let keys = keys(questions, says);
    let title_of = |more: &str| match takes {
        true => title(&keys, says.answers, more, inner),
        false => vec![vec![(cut(&questions.title(), inner), Face::CardTitle)]],
    };
    let plain = title_of("");
    let scrolls = options.len() > room.saturating_sub(plain.len()).max(1);
    // Rows for the most it can say of the options out of view, then what it says.
    let rows = if scrolls {
        title_of(MOST_SCROLLED).len()
    } else {
        plain.len()
    };
    // One option at least, whatever the room.
    let shows = options.len().min(room.saturating_sub(rows).max(1));
    let mut top = top.min(options.len() - shows);
    let mark = match questions.mark() {
        Mark::Option(at) if at < options.len() => Some(at),
        _ => None,
    };
    if let Some(at) = mark {
        top = top.min(at).max((at + 1).saturating_sub(shows));
    }
    let title = match scrolls {
        true => title_of(&scrolled(top, options.len() - top - shows)),
        false => plain,
    };
    let first = title.len();
    let marked = mark.map(|at| first + at - top);
    let mut shown = Rendered::default();
    put_title(&mut shown, &title, margin);
    let multi = questions.current().is_some_and(|asked| asked.multi);
    let dim = (questions.mark() == Mark::Input).then_some(Face::Dim);
    for (at, (label, description)) in options.iter().enumerate().skip(top).take(shows) {
        let mut lead = String::from(if marked == Some(first + at - top) {
            MARK
        } else {
            " "
        });
        let _ = write!(lead, "{} ", at + 1);
        if multi {
            lead.push_str(if questions.marked(at) { "[x] " } else { "[ ] " });
        }
        shown.put("\n", None);
        shown.put(&" ".repeat(margin), None);
        // Oso's lead, then Claude's label and, where the label is whole, its description.
        let (kept, more) = cut_to(&lead, inner);
        shown.put(kept, Some(Face::Prompt));
        shown.put(more, Some(Face::Prompt));
        let mut room = inner.saturating_sub(cells_of(kept) + cells_of(more));
        if !more.is_empty() || room == 0 {
            continue;
        }
        let (text, cells, full) = one_line(label, room);
        shown.put(&text, dim);
        room -= cells;
        if !description.is_empty() && !full && room > GAP {
            shown.put("  ", None);
            let (text, _, _) = one_line(description, room - GAP);
            shown.put(&text, Some(Face::Dim));
        }
    }
    Choices {
        rows: first + shows,
        shown,
        top,
        shows,
        marked,
        takes,
    }
}

/// Puts the title's `rows` in `shown`, each after a `margin` of cells, on the band.
fn put_title(shown: &mut Rendered, rows: &[Pieces], margin: usize) {
    for (at, row) in rows.iter().enumerate() {
        if at > 0 {
            shown.put("\n", Some(Face::CardTitle));
        }
        shown.put(&" ".repeat(margin), Some(Face::CardTitle));
        for (text, face) in row {
            shown.put(text, Some(*face));
        }
    }
}

/// The title's rows, `width` cells wide: `keys`, lit if an answer would be taken now, then
/// `more` and `C-c C-k` at the right, on the keys' last row where they fit. In long words where
/// all fit one row, else in few, and more rows.
fn title(keys: &[Key], lit: bool, more: &str, width: usize) -> Vec<Pieces> {
    let lit = |key: &Key| (*key, lit);
    let mut right: Pieces = Vec::new();
    if !more.is_empty() {
        right.push((more.to_owned(), Face::Dim));
        right.push((" ".repeat(GAP), Face::CardTitle));
    }
    right.extend(chip_rows([lit(&DECLINE)], false, width).remove(0));
    let fits = |row: &Pieces| cells(row) + GAP + cells(&right) <= width;
    let mut rows = chip_rows(keys.iter().map(lit), false, width);
    if !matches!(&rows[..], [row] if fits(row)) {
        rows = chip_rows(keys.iter().map(lit), true, width);
    }
    match rows.last_mut() {
        Some(last) if fits(last) => {}
        // Each on a row of its own where they do not fit one.
        _ if cells(&right) > width && !more.is_empty() => {
            rows.push(right.drain(..2).collect());
            rows.push(Pieces::new());
        }
        _ => rows.push(Pieces::new()),
    }
    if let Some(last) = rows.last_mut() {
        let gap = width.saturating_sub(cells(last) + cells(&right));
        last.push((" ".repeat(gap), Face::CardTitle));
        last.extend(right);
    }
    rows
}

/// How many options are out of view above and below, in oso's marks.
fn scrolled(above: usize, below: usize) -> String {
    let marks = [("↑", above), ("↓", below)];
    let marks = (marks.iter()).filter(|(_, count)| *count > 0);
    let marks: Vec<String> = marks
        .map(|(mark, count)| format!("{mark}{count}"))
        .collect();
    marks.join(" ")
}

/// The first line of Claude's `text`, as much of it as `room` cells show, `…` after it where it
/// has more, with what would break the row or turn it escaped, and a mark that would join what is
/// before it on `◌`; the cells it takes, and whether it filled the row. One pass over its clusters, which
/// stops where the row is full: a label of thousands is not measured whole at each key.
fn one_line(text: &str, room: usize) -> (String, usize, bool) {
    if room == 0 {
        return (String::new(), 0, true);
    }
    // Marks that take no cell are as many as a cluster holds: a row holds no more bytes than this.
    let most = MOST_BYTES_A_CELL * room;
    let mut line = String::new();
    let mut cells = 0;
    // Where it may be cut with a cell left for `…`.
    let mut cut = 0;
    let (mut more, mut full) = (false, false);
    // Not a byte past what the row holds is segmented, and it is measured on its base, which
    // marks join as they would on screen.
    let kept = text.floor_char_boundary(most + 1);
    let held = &text[..kept];
    let held = match joins(text) || osos(text) {
        true => Cow::Owned(format!("{BASE}{held}")),
        false => Cow::Borrowed(held),
    };
    // The cluster before was an escape, whose letters are oso's.
    let mut after_escape = false;
    for cluster in text_clusters(&held, 0) {
        if cluster.text.starts_with('\n') {
            more = true;
            break;
        }
        let start = line.len();
        let escapes = cluster.text.chars().any(escaped);
        let takes = match escapes {
            true => {
                for c in cluster.text.chars() {
                    escape(&mut line, c);
                }
                cells_of(&line[start..])
            }
            // Marks on their own base, measured with it, as they join it on screen.
            false if after_escape && joins(cluster.text) => {
                line.push_str(BASE);
                line.push_str(cluster.text);
                cells_of(&line[start..])
            }
            false => {
                line.push_str(cluster.text);
                cluster.cells
            }
        };
        after_escape = escapes;
        if cells + takes > room || line.len() > most {
            line.truncate(start);
            (more, full) = (true, true);
            break;
        }
        cells += takes;
        if cells < room {
            cut = line.len();
        }
    }
    if !more && kept < text.len() {
        (more, full) = (true, true);
    }
    if more {
        line.truncate(cut);
        line.push_str(CUT);
    }
    // What was measured a cluster at a time is the row's width, or the row is cut to it: a
    // backstop, as the display measures clusters among the others.
    let measured = cells_of(&line);
    if measured > room {
        let (kept, cut) = cut_to(&line, room);
        let cells = cells_of(kept) + cells_of(cut);
        return (format!("{kept}{cut}"), cells, true);
    }
    (line, measured, full)
}

/// Whether Claude's `text` starts as oso's mark or box does on a row: `›`, `[x]`, `[ ]`.
pub(super) fn osos(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some('›') => true,
        Some('[') => matches!(chars.next(), Some(' ' | 'x' | 'X')) && chars.next() == Some(']'),
        _ => false,
    }
}

/// `c` as a row shows it: escaped if it would break the row or turn it.
pub(super) fn escape(line: &mut String, c: char) {
    match c {
        '\t' => line.push_str("\\t"),
        '\r' => line.push_str("\\r"),
        c if escaped(c) => {
            let _ = write!(line, "\\u{{{:x}}}", u32::from(c));
        }
        c => line.push(c),
    }
}

/// Whether `c` would break a row, or turn what is around it.
pub(super) fn escaped(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}' | '\u{2029}' | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}
