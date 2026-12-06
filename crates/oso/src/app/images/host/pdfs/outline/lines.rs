//! An outline buffer's text (ADR 0231, step 5d), as pdf-tools' `pdf-outline` lays it out: one
//! entry a line, two spaces of indent for each level below the top, its title, then its page
//! from 1 in brackets, or `(invalid)` for an entry that goes to no page.
//!
//! Must not depend on: the host or the editor; this makes text of entries.
//!
//! - A title is the PDF's, so it is cleaned first: each control character and run of white
//!   space is one blank, none at either end, and each invisible character, such as a bidi
//!   control, is dropped, so that a line shows what it holds.
//! - The text has no newline at its end, so that `>` stays on the last entry.

use oso_core::display_map::cell::is_invisible;
use oso_view::message::OutlineEntry;

use super::super::lists::Line;

/// The spaces of indent for each level below the top, pdf-tools' `pdf-outline-buffer-indent`.
pub(super) const INDENT: usize = 2;

/// The text of `entries`, and each line's page and depth.
pub(super) fn lay_out(entries: &[OutlineEntry]) -> (String, Vec<Line>) {
    let mut text = String::new();
    let mut lines = Vec::with_capacity(entries.len());
    for entry in entries {
        if !lines.is_empty() {
            text.push('\n');
        }
        text.extend(std::iter::repeat_n(' ', INDENT * usize::from(entry.depth)));
        text.push_str(&clean(&entry.title));
        match entry.page {
            Some(page) => text.push_str(&format!(" ({})", u64::from(page) + 1)),
            None => text.push_str(" (invalid)"),
        }
        lines.push(Line {
            page: entry.page,
            depth: entry.depth,
        });
    }
    (text, lines)
}

/// `title` as a line shows it: each control character and run of white space one blank, none
/// at either end, and no invisible character.
pub(super) fn clean(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut gap = false;
    for c in title.chars() {
        if c.is_control() || c.is_whitespace() {
            gap = true;
        } else if !is_invisible(c) {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        }
    }
    out
}

/// The line `.` moves to for `page`, from 0, as pdf-tools' `pdf-outline-position-of-page` finds
/// it: the first whose entry goes to that page or one after it, else the last.
pub(super) fn line_of_page(lines: &[Line], page: u32) -> usize {
    lines
        .iter()
        .position(|line| line.page.is_some_and(|at| at >= page))
        .unwrap_or_else(|| lines.len().saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use oso_view::message::OutlineEntry;

    use super::{Line, clean, lay_out, line_of_page};

    fn entry(depth: u8, page: Option<u32>, title: &str) -> OutlineEntry {
        OutlineEntry {
            depth,
            page,
            title: title.into(),
        }
    }

    #[test]
    fn each_entry_is_a_line_indented_by_its_depth_with_its_page_from_one() {
        let entries = [
            entry(0, Some(0), "One"),
            entry(1, Some(2), "One, a"),
            entry(2, None, "Nowhere"),
            entry(0, Some(9), "Two"),
        ];
        let (text, lines) = lay_out(&entries);
        assert_eq!(
            text,
            "One (1)\n  One, a (3)\n    Nowhere (invalid)\nTwo (10)"
        );
        assert_eq!(
            lines[1],
            Line {
                page: Some(2),
                depth: 1
            }
        );
        assert_eq!(lines.len(), 4);
        assert_eq!(lay_out(&[]).0, "");
    }

    #[test]
    fn a_title_s_controls_and_invisible_characters_are_not_shown() {
        assert_eq!(clean("  Two\nlines\t here "), "Two lines here");
        // A bidi override and a zero-width space would hide what the line holds.
        assert_eq!(clean("ab\u{202e}cd\u{200b}ef"), "abcdef");
        assert_eq!(clean("\u{1b}[31mred"), "[31mred");
        assert_eq!(clean("日本語の章"), "日本語の章");
        assert_eq!(clean("\u{7}\u{200f}"), "");
    }

    #[test]
    fn the_current_page_s_entry_is_the_first_at_or_after_it() {
        let lines: Vec<Line> = [Some(0), None, Some(4), Some(4), Some(7)]
            .into_iter()
            .map(|page| Line { page, depth: 0 })
            .collect();
        assert_eq!(line_of_page(&lines, 0), 0);
        assert_eq!(line_of_page(&lines, 3), 2);
        assert_eq!(line_of_page(&lines, 4), 2);
        assert_eq!(line_of_page(&lines, 5), 4);
        assert_eq!(
            line_of_page(&lines, 99),
            4,
            "past the last entry, the last line"
        );
        assert_eq!(line_of_page(&[], 3), 0);
    }
}
