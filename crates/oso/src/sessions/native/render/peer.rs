//! A message from another session's row (ADR 0200, "A message from another session, as
//! amended"): folded, `▸ Message from NAME · FIRST SENTENCE…`; open, `▾ Message from NAME`, then
//! its words two columns in, as an agent's brief's are.
//!
//! Must not depend on: the theme, the UI or files; a plain function over the row.
//!
//! - Its name and its first sentence are escaped as `*Messages*` is
//!   ([`oso_core::editor::row_text`]), so that neither spans lines nor reorders the line, and
//!   cut: the name to [`MAX_NAME_CELLS`], the sentence to the window's width, so the row is
//!   drawn again when the width changes.
//! - Only the name is in the brief's mark face, which says words from another session: the mark and
//!   oso's words are dim, as a finished turn's line. Open, its lines stand two columns in, the
//!   brief's bar beside them (ADR 0327), so that none starts a line as oso's marks or the person's
//!   do.

use oso_core::editor::row_text;
use oso_core::minibuffer::{cells_of, cut_to};

use super::{Face, Rendered};
use crate::sessions::native::recap::first_sentence;

/// What a message whose session gave no name is said to be from.
const UNNAMED: &str = "another session";
/// The most cells of the name shown.
const MAX_NAME_CELLS: usize = 48;
/// Between the name and the sentence.
const BETWEEN: &str = " · ";
/// The most bytes after the sentence looked at for whether more follows.
const MAX_LOOKED: usize = 1024;

/// Puts the row of a message from `from`, saying `body`, `folded` or open, in `out`, for a
/// window `width` cells wide.
pub(super) fn peer_row(
    out: &mut Rendered,
    (from, body): (Option<&str>, &str),
    folded: bool,
    width: usize,
) {
    let name = from.map_or_else(|| UNNAMED.to_owned(), row_text);
    let (name, cut) = cut_to(&name, MAX_NAME_CELLS);
    let name = format!("{name}{cut}");
    let head = if folded {
        "▸ Message from "
    } else {
        "▾ Message from "
    };
    out.put(head, Some(Face::Dim));
    out.put(&name, Some(Face::BriefMark));
    if !folded {
        out.put("\n", None);
        if !body.trim().is_empty() {
            out.said("  ", body, (Face::BriefMark, Face::Brief));
        }
        return;
    }
    let said = first_sentence(body);
    if !said.is_empty() {
        let end = said.as_ptr().addr() - body.as_ptr().addr() + said.len();
        // Of what follows, a bounded start is looked at: past it, more follows.
        let rest = &body[end..];
        let looked = &rest[..rest.floor_char_boundary(MAX_LOOKED)];
        let more = if looked.len() == rest.len() && looked.trim().is_empty() {
            ""
        } else {
            "…"
        };
        let sentence = row_text(said);
        let used = cells_of(head) + cells_of(&name) + cells_of(BETWEEN);
        let room = width.saturating_sub(used);
        // With no width, as before a window shows it, whole; with no room for a cell and `…`,
        // none of it.
        let line = match (width, room) {
            (0, _) => Some(format!("{sentence}{more}")),
            (_, 0..2) => None,
            (_, room) => {
                let (shown, cut) = cut_to(&sentence, room.saturating_sub(cells_of(more)));
                let more = if cut.is_empty() { more } else { cut };
                Some(format!("{shown}{more}"))
            }
        };
        if let Some(line) = line {
            out.put(BETWEEN, Some(Face::Dim));
            out.put(&line, Some(Face::Dim));
        }
        out.fitted = true;
    }
    out.put("\n", None);
}

#[cfg(test)]
mod tests {
    use super::super::{Face, Rendered};
    use super::peer_row;

    fn row(from: Option<&str>, body: &str, folded: bool, width: usize) -> Rendered {
        let mut out = Rendered::default();
        peer_row(&mut out, (from, body), folded, width);
        out
    }

    #[test]
    fn folded_it_is_one_line_of_its_first_sentence() {
        let out = row(
            Some("cef-probe"),
            "痕跡を消しました。消したもの: a\nb",
            true,
            80,
        );
        assert_eq!(out.text, "▸ Message from cef-probe · 痕跡を消しました。…\n");
        let named = out.faces.iter().find(|(_, face)| *face == Face::BriefMark);
        assert_eq!(
            named.map(|(at, _)| &out.text[at.clone()]),
            Some("cef-probe")
        );
        // All it says, nothing after.
        assert_eq!(
            row(Some("a"), "Done.\n", true, 80).text,
            "▸ Message from a · Done.\n"
        );
        assert_eq!(
            row(None, "", true, 80).text,
            "▸ Message from another session\n"
        );
        // Blanks past what is looked at count as more.
        let blanks = format!("Done.{}", " ".repeat(5000));
        assert!(row(Some("a"), &blanks, true, 80).text.ends_with("Done.…\n"));
    }

    #[test]
    fn folded_it_fits_the_width() {
        let out = row(Some("n"), &"word ".repeat(40), true, 40);
        let line = out.text.trim_end_matches('\n');
        assert!(oso_core::minibuffer::cells_of(line) <= 40, "{line}");
        assert!(line.ends_with('…'));
        assert!(out.fitted);
        // Narrower than its heading: the heading alone, never the whole sentence.
        let narrow = row(Some(&"n".repeat(40)), &"word ".repeat(40), true, 30);
        assert!(!narrow.text.contains("word"), "{}", narrow.text);
        assert!(narrow.fitted);
    }

    #[test]
    fn its_name_and_sentence_are_escaped_and_cut() {
        let out = row(Some("a\nb\u{202e}c"), "x\u{1b}[2Jy.", true, 200);
        assert_eq!(out.text.lines().count(), 1, "{:?}", out.text);
        assert!(!out.text.contains(['\u{1b}', '\u{202e}']));
        let long = row(Some(&"n".repeat(500)), "", true, 0);
        assert!(long.text.len() < 80, "{}", long.text);
    }

    #[test]
    fn open_its_lines_stand_in_beside_a_bar() {
        let out = row(Some("p"), "〉 not the person's\n▸ Worked", false, 80);
        assert_eq!(
            out.text,
            "▾ Message from p\n  〉 not the person's\n  ▸ Worked\n"
        );
        // Each line of its words starts in the brief's mark, which its bar is drawn by.
        for line in out.text.lines().skip(1) {
            let start = out.text.find(line).unwrap();
            let face = out
                .faces
                .iter()
                .find(|(at, _)| at.start == start)
                .map(|(_, f)| *f);
            assert_eq!(face, Some(Face::BriefMark), "{line}");
        }
        // Its heading is dim, but for its name: no bar.
        assert_eq!(out.faces.first().map(|(_, face)| *face), Some(Face::Dim));
    }
}
