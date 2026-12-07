//! The text of a PDF's occur list (ADR 0231, step 6c), as pdf-tools' `pdf-occur` lays it out: a
//! header that counts the matches and the pages left, then one line a match: its page from 1,
//! right-aligned, `: `, and the line of the page's text it is on.
//!
//! Must not depend on: the host or the editor; this makes text of a page's text.
//!
//! - A match's line runs from the line break before it to the one after it; a match across
//!   lines takes them all, each break shown as `\n`, as pdf-tools shows it.
//! - The page's text is the PDF's, so a line is cleaned as an outline's titles are: each
//!   control character and run of white space is one blank, none at either end, and each
//!   invisible character, such as a bidi control, is dropped. A line is cut after
//!   [`MOST_CHARS`] characters, with `…`.
//! - Where the match is in its line is kept through the cleaning, for its highlight.
//! - The text has no newline at its end, so that the last line is the last match's.

use std::ops::Range;

use oso_core::display_map::cell::is_invisible;

/// The most characters of a page's line a list's line shows.
pub(super) const MOST_CHARS: usize = 200;

/// One match listed: its page, from 0, its line, cleaned, and where the match is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Listed {
    pub(super) page: u32,
    pub(super) line: String,
    pub(super) mark: Range<usize>,
}

/// The line of `text` the match at `at`, in bytes, is on, as the list shows it, and where the
/// match is in it.
pub(super) fn line_of(text: &str, at: Range<usize>) -> (String, Range<usize>) {
    let start = text[..at.start].rfind('\n').map_or(0, |found| found + 1);
    let end = text[at.end..]
        .find('\n')
        .map_or(text.len(), |found| at.end + found);
    let inside = at.start - start..at.end - start;
    let mut out = String::new();
    // A run of white space or controls passed, and whether the match takes any of it.
    let mut gap: Option<bool> = None;
    let mut chars = 0;
    let (mut from, mut to) = (None, None);
    for (offset, c) in text[start..end].char_indices() {
        let shown = if c == '\n' {
            "\\n"
        } else if c.is_control() || c.is_whitespace() {
            gap = Some(gap.unwrap_or(false) || inside.contains(&offset));
            continue;
        } else if is_invisible(c) {
            continue;
        } else {
            ""
        };
        if chars >= MOST_CHARS {
            out.push('…');
            break;
        }
        if let Some(marked) = gap.take()
            && !out.is_empty()
        {
            if marked && from.is_none() {
                from = Some(out.len());
            }
            out.push(' ');
            if marked {
                to = Some(out.len());
            }
        }
        let marked = inside.contains(&offset);
        if marked && from.is_none() {
            from = Some(out.len());
        }
        if shown.is_empty() {
            out.push(c);
        } else {
            out.push_str(shown);
        }
        if marked {
            to = Some(out.len());
        }
        chars += 1;
    }
    let from = from.unwrap_or(out.len());
    (out, from..to.unwrap_or(from))
}

/// The list's text for the PDF named `name` of `pages` pages, with `listed`, and its matches'
/// places in it; while `left` pages are still to be searched, the header says so, and if
/// `stopped`, that the list stopped at its most.
pub(super) fn lay_out(
    name: &str,
    pages: u32,
    listed: &[Listed],
    left: u32,
    stopped: bool,
) -> (String, Vec<Range<usize>>) {
    let count = listed.len();
    let plural = if count == 1 { "" } else { "es" };
    let mut text = format!(
        "{count} match{plural} in document `{}`",
        line_of(name, 0..0).0
    );
    if left > 0 {
        text.push_str(&format!(" [{left} pages left]"));
    }
    if stopped {
        text.push_str(" [stopped: too many matches]");
    }
    let width = pages.max(1).to_string().len();
    let mut marks = Vec::with_capacity(count);
    for each in listed {
        let page = u64::from(each.page) + 1;
        text.push_str(&format!("\n{page:>width$}: "));
        let at = text.len();
        text.push_str(&each.line);
        marks.push(at + each.mark.start..at + each.mark.end);
    }
    (text, marks)
}

#[cfg(test)]
mod tests {
    use super::{Listed, MOST_CHARS, lay_out, line_of};

    fn line(text: &str, found: &str) -> (String, String) {
        let start = text.find(found).unwrap();
        let (line, mark) = line_of(text, start..start + found.len());
        let marked = line[mark].to_owned();
        (line, marked)
    }

    #[test]
    fn a_match_s_line_is_its_own_between_breaks_and_one_across_breaks_shows_them() {
        let text = "first line\nthe word here\nlast";
        assert_eq!(line(text, "word"), ("the word here".into(), "word".into()));
        assert_eq!(line(text, "first"), ("first line".into(), "first".into()));
        assert_eq!(line(text, "last"), ("last".into(), "last".into()));
        assert_eq!(
            line(text, "here\nlast"),
            ("the word here\\nlast".into(), "here\\nlast".into())
        );
    }

    #[test]
    fn a_line_is_cleaned_and_cut_and_its_mark_follows() {
        // Runs of white space and controls are one blank, none at the ends, and a bidi control
        // is gone.
        let text = "  a\t\u{7}b \u{202e}word\u{202c}  c ";
        assert_eq!(line(text, "word"), ("a b word c".into(), "word".into()));
        // A match of white space within words is the blank it became.
        assert_eq!(line("a  b", "  "), ("a b".into(), " ".into()));
        // Past the most characters, `…`, and a match past it marks nothing.
        let long = format!("{}word", "x".repeat(MOST_CHARS));
        let (shown, marked) = line(&long, "word");
        assert_eq!(shown, format!("{}…", "x".repeat(MOST_CHARS)));
        assert_eq!(marked, "");
    }

    #[test]
    fn the_list_counts_its_matches_and_the_pages_left_with_pages_aligned() {
        let listed = |page: u32, line: &str| Listed {
            page,
            line: line.into(),
            mark: 0..1,
        };
        let (text, marks) = lay_out(
            "a.pdf",
            12,
            &[listed(1, "two"), listed(10, "eleven")],
            3,
            false,
        );
        assert_eq!(
            text,
            "2 matches in document `a.pdf` [3 pages left]\n 2: two\n11: eleven"
        );
        let shown: Vec<&str> = marks.iter().map(|mark| &text[mark.clone()]).collect();
        assert_eq!(shown, ["t", "e"]);
        let (text, _) = lay_out("a\u{202e}.pdf", 1, &[listed(0, "x")], 0, true);
        assert_eq!(
            text,
            "1 match in document `a.pdf` [stopped: too many matches]\n1: x"
        );
        let (text, marks) = lay_out("a.pdf", 3, &[], 0, false);
        assert_eq!(
            (text.as_str(), marks.len()),
            ("0 matches in document `a.pdf`", 0)
        );
    }
}
