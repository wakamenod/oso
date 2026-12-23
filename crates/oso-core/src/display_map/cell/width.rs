//! How many cells a cluster of text takes: its East Asian Width, but for the enclosed numbers
//! and letters, which are ambiguous or neutral and take two (ADR 0345).
//!
//! Must not depend on: fonts, glyph metrics or editor state.

use unicode_width::UnicodeWidthStr;

/// The cells `cluster`, which is text, takes: 1 or 2.
pub(super) fn text_cells(cluster: &str) -> usize {
    if cluster.starts_with(is_enclosed) {
        2
    } else {
        cluster.width().clamp(1, 2)
    }
}

/// Whether a cluster that starts with `c` takes two cells: `①`, `⑴`, `⒈`, `Ⓐ`, `⓪`, `⓫` and the
/// rest of the Enclosed Alphanumerics block, and `❶` to `❿`, which go on in it at `⓫`.
///
/// `㉑` and later ones are full width as they are. Roman numerals are left out, as fonts for
/// code draw them in one cell.
fn is_enclosed(c: char) -> bool {
    matches!(c, '\u{2460}'..='\u{24ff}' | '\u{2776}'..='\u{277f}')
}

#[cfg(test)]
mod tests {
    use unicode_width::UnicodeWidthChar;

    use super::super::{CellKind, Clusters, classify};

    fn cells(cluster: &str) -> usize {
        classify(cluster).1
    }

    #[test]
    fn enclosed_numbers_and_letters_take_two_cells() {
        for text in [
            "①", "⑳", "⑴", "⒇", "⒈", "⒛", "⒜", "⒵", "Ⓐ", "Ⓩ", "ⓐ", "ⓩ", "⓪", "⓫", "⓿", "❶", "❿",
        ] {
            assert_eq!(classify(text), (CellKind::Text, 2), "{text}");
        }
        assert_eq!(cells("㉑"), 2, "full width as it is");
    }

    #[test]
    fn only_they_differ_from_their_east_asian_width() {
        let mut utf8 = [0; 4];
        let differ: Vec<char> = ('\0'..=char::MAX)
            .filter(|c| {
                let (kind, cells) = classify(c.encode_utf8(&mut utf8));
                kind == CellKind::Text && cells != c.width().unwrap_or(1).clamp(1, 2)
            })
            .collect();
        let listed: Vec<char> = ('\u{2460}'..='\u{24ff}')
            .chain('\u{2776}'..='\u{277f}')
            .collect();
        assert_eq!(differ, listed);
    }

    #[test]
    fn neighbours_and_roman_numerals_take_one_cell() {
        for text in ["\u{245f}", "─", "❵", "➀", "Ⅰ", "Ⅻ", "ⅰ", "ⅹ", "🄰"] {
            assert_eq!(cells(text), 1, "{text}");
        }
    }

    #[test]
    fn marks_and_variation_selectors_change_nothing() {
        for text in ["①\u{301}", "①\u{20dd}", "Ⓜ\u{fe0e}", "Ⓜ\u{fe0f}"] {
            assert_eq!(cells(text), 2, "{text}");
        }
    }

    #[test]
    fn a_line_counts_them_wherever_they_are() {
        let line: Vec<(usize, usize)> = Clusters::new("a①b漢⑴❶c")
            .map(|(offset, _, _, cells)| (offset, cells))
            .collect();
        assert_eq!(
            line,
            [(0, 1), (1, 2), (4, 1), (5, 2), (8, 2), (11, 2), (14, 1)]
        );
    }
}
