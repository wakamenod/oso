//! oso's wake's row (ADR 0302, "It shows as a row"): folded, `▸ Woken by oso · fix-login
//! ended, docs-pass failed`; open, `▾ Woken by oso`, then its words three columns in. All in
//! oso's own dim face: never the person's `〉`, nor a brief's or a peer message's band.
//!
//! Must not depend on: the theme, the UI or files; a plain function over the row.
//!
//! - Folded, it says the row's words oso kept when it sent the wake, or, for one read from the
//!   transcript or carried over a restart, its first worker's line; escaped as `*Messages*` is
//!   ([`oso_core::editor::row_text`]) and cut to the window's width, so the row is drawn again
//!   when the width changes.

use oso_core::editor::row_text;
use oso_core::minibuffer::{cells_of, cut_to};

use super::{Face, Rendered};

/// Between the heading and the words.
const BETWEEN: &str = " · ";
/// The start of each worker's line in the wake's text.
const ITEM: &str = "- ";

/// Puts the row of oso's wake, whose row's words are `summary`, if kept, saying `body`,
/// `folded` or open, in `out`, for a window `width` cells wide.
pub(super) fn wake_row(
    out: &mut Rendered,
    (summary, body): (Option<&str>, &str),
    folded: bool,
    width: usize,
) {
    if !folded {
        out.put("▾ Woken by oso\n", Some(Face::Dim));
        out.lines(body, "   ", Some(Face::Dim), Some(Face::Dim));
        return;
    }
    let head = "▸ Woken by oso";
    out.put(head, Some(Face::Dim));
    let items = || body.lines().filter_map(|line| line.strip_prefix(ITEM));
    let words = match summary {
        Some(summary) => summary.to_owned(),
        None => {
            let more = if items().nth(1).is_some() { "…" } else { "" };
            items()
                .next()
                .map_or(String::new(), |first| format!("{first}{more}"))
        }
    };
    let words = row_text(&words);
    let room = width.saturating_sub(cells_of(head) + cells_of(BETWEEN));
    // With no width, as before a window shows it, whole; with no room for a cell and `…`,
    // none of it.
    let shown = match (width, room) {
        _ if words.is_empty() => None,
        (0, _) => Some(words),
        (_, 0..2) => None,
        (_, room) => {
            let (shown, cut) = cut_to(&words, room);
            Some(format!("{shown}{cut}"))
        }
    };
    if let Some(shown) = shown {
        out.put(&format!("{BETWEEN}{shown}"), Some(Face::Dim));
    }
    out.fitted = true;
    out.put("\n", None);
}

#[cfg(test)]
mod tests {
    use super::super::{Face, Rendered};
    use super::wake_row;
    use crate::sessions::wake::notice::HEADER;

    fn row(summary: Option<&str>, body: &str, folded: bool, width: usize) -> Rendered {
        let mut out = Rendered::default();
        wake_row(&mut out, (summary, body), folded, width);
        out
    }

    fn body() -> String {
        format!("{HEADER}\n- fix-login: turn ended after 4m12s.\n- docs-pass: failed: API error.\n")
    }

    #[test]
    fn folded_it_says_its_words_or_its_first_worker() {
        let out = row(Some("fix-login ended, docs-pass failed"), &body(), true, 80);
        assert_eq!(
            out.text,
            "▸ Woken by oso · fix-login ended, docs-pass failed\n"
        );
        let out = row(None, &body(), true, 80);
        assert_eq!(
            out.text,
            "▸ Woken by oso · fix-login: turn ended after 4m12s.…\n"
        );
        assert_eq!(row(None, HEADER, true, 80).text, "▸ Woken by oso\n");
        // All of it is oso's dim face: no band, no prompt mark.
        assert!(out.faces.iter().all(|(_, face)| *face == Face::Dim));
    }

    #[test]
    fn folded_it_fits_the_width_and_is_escaped() {
        let out = row(Some(&"w ".repeat(60)), &body(), true, 40);
        let line = out.text.trim_end_matches('\n');
        assert!(oso_core::minibuffer::cells_of(line) <= 40, "{line}");
        assert!(out.fitted);
        let out = row(Some("a\nb\u{1b}[2J"), &body(), true, 80);
        assert_eq!(out.text.lines().count(), 1, "{:?}", out.text);
        assert!(!out.text.contains('\u{1b}'));
    }

    #[test]
    fn open_its_lines_stand_in() {
        let out = row(Some("x"), &body(), false, 80);
        let mut lines = out.text.lines();
        assert_eq!(lines.next(), Some("▾ Woken by oso"));
        assert!(lines.all(|line| line.starts_with("   ")), "{}", out.text);
        assert!(out.faces.iter().all(|(_, face)| *face == Face::Dim));
    }
}
