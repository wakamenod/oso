//! A breakpoint kept while its file was not open (ADR 0371): its line's number, its condition, and a mark made
//! from the line's text, by which the line is found again in a text that came with no edits known.
//!
//! Must not depend on: `buffer`, `editor` or `window`; it sees only texts.
//!
//! - A mark is a number of 32 bits, no text. Two lines can have the same one, as two that read alike do, so
//!   a line that is not at its number is taken only if it is the one near there with that mark.
//! - The mark is written to a file and read by a later oso, so how it is made never changes.

use std::collections::HashMap;

use super::{Condition, LINES_READ, LONGEST, LineAt, NEAR, SHORT, read};
use crate::rope::Rope;

/// A breakpoint and its line as they are kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptLine {
    /// Its row, from 0.
    pub row: usize,
    /// Made from its text, the blanks around it left out. `None` for a blank line or one too long to compare.
    pub mark: Option<u32>,
    pub condition: Option<Condition>,
}

/// Where each of `lines` is in `text`. One that is not `there` stays at its number, within the text.
/// At most [`LINES_READ`] lines are read for all of them, each once; past that a line that is not at its
/// number is not found.
pub(crate) fn find(text: &Rope, lines: &[KeptLine]) -> Vec<LineAt> {
    let last = text.line_count().saturating_sub(1);
    let mut near = Near {
        text,
        left: LINES_READ,
        marks: HashMap::new(),
    };
    (lines.iter())
        .map(|line| {
            let row = line.row.min(last);
            if row == line.row && mark(text, row) == line.mark {
                return LineAt { row, there: true };
            }
            let found = line.mark.and_then(|mark| near.only(mark, line.row));
            LineAt {
                row: found.unwrap_or(row),
                there: found.is_some(),
            }
        })
        .collect()
}

/// The marks of the lines read so far.
struct Near<'a> {
    text: &'a Rope,
    left: usize,
    marks: HashMap<usize, Option<u32>>,
}

impl Near<'_> {
    /// The one line near `row` that has the mark `wanted`; `None` if there is none or more than one, or if
    /// too many had to be read to know.
    fn only(&mut self, wanted: u32, row: usize) -> Option<usize> {
        let mut found = None;
        for at in row.saturating_sub(NEAR)..row.saturating_add(NEAR + 1).min(self.text.line_count())
        {
            if self.mark(at)? == Some(wanted) && found.replace(at).is_some() {
                return None;
            }
        }
        found
    }

    /// The mark of the line `row`; `None` past the limit.
    fn mark(&mut self, row: usize) -> Option<Option<u32>> {
        if let Some(&mark) = self.marks.get(&row) {
            return Some(mark);
        }
        let cost = 1 + self.text.line_len(row).min(LONGEST) / SHORT;
        self.left = self.left.checked_sub(cost)?;
        let mark = mark(self.text, row);
        self.marks.insert(row, mark);
        Some(mark)
    }
}

/// The mark of the line `row`: FNV-1a of its text, 64 bits folded to 32.
pub(super) fn mark(text: &Rope, row: usize) -> Option<u32> {
    let line = read(text, row).filter(|line| !line.is_empty())?;
    let hash = (line.bytes()).fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let [a, b, c, d, e, f, g, h] = hash.to_le_bytes();
    Some(u32::from_le_bytes([a ^ e, b ^ f, c ^ g, d ^ h]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(text: &Rope, row: usize) -> KeptLine {
        KeptLine {
            row,
            mark: mark(text, row),
            condition: None,
        }
    }

    fn numbered(lines: std::ops::Range<usize>) -> String {
        lines.map(|line| format!("line {line}\n")).collect()
    }

    /// Where the line `row` of `before` is in `after`.
    fn moved(before: &str, row: usize, after: &str) -> (usize, bool) {
        let line = kept(&Rope::from(before), row);
        let at = find(&Rope::from(after), &[line])[0];
        (at.row, at.there)
    }

    #[test]
    fn a_mark_is_made_as_it_was_when_it_was_written() {
        let text = Rope::from("  let total = 1;\n\nl\u{e9}\n");
        let marks: Vec<_> = (0..3).map(|row| kept(&text, row).mark).collect();
        assert_eq!(marks, [Some(0x857d_c19d), None, Some(0x0d74_431a)]);
    }

    #[test]
    fn a_line_at_its_number_stands_there_whatever_else_reads_the_same() {
        assert_eq!(moved("a\nb\na\n", 2, "a\na\na\n"), (2, true));
        assert_eq!(moved("a\n\nb\n", 1, "c\n\n\n"), (1, true));
        assert_eq!(moved("a\n  b\n", 1, "a\n\tb  \n"), (1, true));
    }

    #[test]
    fn a_line_alone_near_its_number_is_found_and_one_further_away_is_not() {
        let before = numbered(0..500);
        assert_eq!(moved(&before, 7, &format!("new\n{before}")), (8, true));
        assert_eq!(moved(&before, 7, &numbered(3..500)), (4, true));
        let below = |lines: usize| format!("{}{}", "new\n".repeat(lines), before);
        assert_eq!(moved(&before, 7, &below(200)), (207, true));
        assert_eq!(moved(&before, 7, &below(201)), (7, false));
        assert_eq!(moved(&before, 407, &numbered(200..500)), (207, true));
        assert_eq!(moved(&before, 407, &numbered(201..500)), (299, false));
    }

    #[test]
    fn a_line_that_is_gone_or_could_be_one_of_several_stays_at_its_number() {
        assert_eq!(moved("a\nb\nc\n", 1, "a\nx\nc\n"), (1, false));
        assert_eq!(moved("a\n}\nc\n", 1, "}\nx\n}\n"), (1, false));
        assert_eq!(
            moved("a\n\nc\n", 1, "\nx\nc\n"),
            (1, false),
            "a blank line has no mark"
        );
        assert_eq!(moved("a\nb\nc", 2, "x"), (0, false), "within the text");
        assert_eq!(moved("a", 0, ""), (0, false));
        let long = "x".repeat(2000);
        assert_eq!(
            moved(&format!("a\n{long}\n"), 1, &format!("a\nb\n{long}\n")),
            (1, false)
        );
    }

    #[test]
    fn many_that_moved_together_are_all_found_as_each_line_is_read_once() {
        let before = numbered(0..1000);
        let (text, new) = (
            Rope::from(&before[..]),
            Rope::from(&*format!("a\nb\n{before}")),
        );
        let lines: Vec<_> = (0..1000).map(|row| kept(&text, row)).collect();
        let found = find(&new, &lines);
        assert!(found.iter().enumerate().all(|(row, at)| *at
            == LineAt {
                row: row + 2,
                there: true
            }));
    }

    #[test]
    fn past_the_limit_only_a_line_at_its_number_is_found() {
        let before = numbered(0..30_000);
        let text = Rope::from(&before[..]);
        let rows = [100, 5_000, 29_000];
        let mut lines: Vec<_> = (0..60).map(|nth| kept(&text, nth * 450)).collect();
        lines.extend(rows.map(|row| kept(&text, row)));
        let new = Rope::from(&*format!("a\n{}", &before[..before.len() - 1]));
        let found = find(&new, &lines);
        assert!(found[..20].iter().all(|at| at.there));
        assert!(!found[59].there);
        assert!(find(&text, &lines).iter().all(|at| at.there));
    }
}
