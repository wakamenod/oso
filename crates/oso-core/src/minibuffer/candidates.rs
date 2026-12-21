//! Where the parts of a candidate's row go: its text, its binding after it in parentheses, and
//! its annotation in a column the rows shown share, cut where the row is narrow (ADR 0076).
//!
//! Must not depend on: `editor`, `command` or `keymap`; it places text in cells.
//!
//! The annotations start at one column, after the longest text and binding of the rows shown,
//! and at most halfway across, so they read as a column. A row whose own text reaches past it
//! starts its annotation further on. The annotation goes first: it is cut with `…` at the row's
//! end, and goes once fewer than [`MIN_ANNOTATION`] cells of it would show. Then the binding
//! goes, and then the text is cut with `…` at the row's end. So the text is never cut while
//! anything else shows.
//!
//! A row may have an aside, a session's repository, in a column of its own where the
//! annotations would start, the annotations after the widest aside shown (ADR 0332). It goes
//! after the annotation, unless what is typed matched in it: then the text is cut first.

use super::{CUT, cells_of, cut_middle, cut_to};

/// The fewest cells of an annotation a row shows, cut, before it shows none.
pub(crate) const MIN_ANNOTATION: usize = 8;

/// The cells between a candidate's text and its binding.
const BINDING_GAP: usize = 1;

/// The fewest cells between what is on the left of a row and its annotation.
const ANNOTATION_GAP: usize = 2;

/// What opens a binding shown after a candidate: `(C-x C-s)`.
pub const BINDING_OPEN: &str = "(";

/// What closes it.
pub const BINDING_CLOSE: &str = ")";

/// Where the parts of one candidate's row go, in columns from the row's first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CandidateRow {
    /// How many bytes of the candidate's text show.
    pub text: usize,
    /// Whether the text was cut, and a `…` follows what shows of it.
    pub text_cut: bool,
    /// The column of its binding's opening parenthesis, if it shows.
    pub binding: Option<usize>,
    /// The column of its annotation, how many bytes of it show and whether a `…` follows
    /// them, if it shows.
    pub annotation: Option<(usize, usize, bool)>,
}

/// The cells of `text` and of `binding` after it, in parentheses.
fn keyed_cells(text: &str, binding: &str) -> usize {
    let binding = cells_of(binding);
    cells_of(text)
        + if binding > 0 {
            BINDING_GAP + binding + 2
        } else {
            0
        }
}

/// The column the annotations of rows of `columns` cells start at: after the longest text and
/// binding among `rows`, and at most halfway across.
pub fn annotation_column<'a>(
    rows: impl IntoIterator<Item = (&'a str, &'a str)>,
    columns: usize,
) -> usize {
    let longest = rows
        .into_iter()
        .map(|(text, binding)| keyed_cells(text, binding))
        .max()
        .unwrap_or(0);
    (longest + ANNOTATION_GAP).min(columns / 2)
}

/// Where `text`, `binding` and `annotation` go in a row of `columns` cells, with the annotation
/// at `column` or, past the text and binding, further on. `binding` and `annotation` may be
/// empty.
pub fn candidate_row(
    text: &str,
    binding: &str,
    annotation: &str,
    columns: usize,
    column: usize,
) -> CandidateRow {
    let (text_cells, binding_cells) = (cells_of(text), cells_of(binding));
    let keyed = keyed_cells(text, binding);
    let whole = |binding| CandidateRow {
        text: text.len(),
        text_cut: false,
        binding,
        annotation: None,
    };
    let binding_at = (binding_cells > 0).then_some(text_cells + BINDING_GAP);
    if !annotation.is_empty() {
        let at = column.max(keyed + ANNOTATION_GAP);
        let room = columns.saturating_sub(at);
        let (shown, cut) = cut_to(annotation, room);
        if room >= MIN_ANNOTATION || (cut.is_empty() && room > 0) {
            return CandidateRow {
                annotation: Some((at, shown.len(), cut == CUT)),
                ..whole(binding_at)
            };
        }
    }
    if binding_cells > 0 && keyed <= columns {
        return whole(binding_at);
    }
    // A row of no cells has no room for a `…` either.
    if columns == 0 {
        return CandidateRow {
            text: 0,
            ..whole(None)
        };
    }
    let (shown, cut) = cut_to(text, columns);
    let shown = if cut == CUT {
        before_a_part_of_a_site(text, shown)
    } else {
        shown
    };
    CandidateRow {
        text: shown.len(),
        text_cut: cut == CUT,
        binding: None,
        annotation: None,
    }
}

/// The most cells an aside takes: a longer one is cut in its middle (ADR 0332).
pub(crate) const ASIDE_MOST: usize = 20;

/// The fewest cells of its text a row keeps before an aside that matched what is typed goes.
const NAME_FEWEST: usize = 16;

/// Where a row's aside goes (ADR 0332): its column, and the bytes of it that show, its start up
/// to `head` and its end from `tail`, with a `…` between them where `head < tail`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsideAt {
    pub column: usize,
    pub head: usize,
    pub tail: usize,
}

/// The cells `aside` takes, and what shows of it, cut in its middle to [`ASIDE_MOST`].
fn aside_shown(aside: &str) -> (usize, usize, usize) {
    match cut_middle(aside, ASIDE_MOST) {
        None => (cells_of(aside), aside.len(), aside.len()),
        Some((head, tail)) => (
            cells_of(head) + cells_of(CUT) + cells_of(tail),
            head.len(),
            aside.len() - tail.len(),
        ),
    }
}

/// The column the asides of rows of `columns` cells start at, at `column`, and the one their
/// annotations start at, after the widest of `asides` (ADR 0332).
pub fn aside_columns<'a>(
    column: usize,
    asides: impl IntoIterator<Item = &'a str>,
) -> (usize, usize) {
    let widest = (asides.into_iter())
        .map(|aside| aside_shown(aside).0)
        .max()
        .unwrap_or(0);
    (column, column + widest + ANNOTATION_GAP)
}

/// Where `text`, `binding`, `aside` and `annotation` go in a row of `columns` cells, the aside
/// at `columns_at.0` and the annotation at `columns_at.1`, or further on past what is before
/// them (ADR 0332). On a narrow row the annotation goes first, as [`candidate_row`] cuts it; then
/// the aside, unless `matched`, a match of what is typed in it, when the text is cut first, down
/// to [`NAME_FEWEST`] cells; then the binding, and then the text is cut.
pub fn aside_row(
    (text, binding, aside, annotation): (&str, &str, &str, &str),
    columns: usize,
    columns_at: (usize, usize),
    matched: bool,
) -> (CandidateRow, Option<AsideAt>) {
    let keyed = keyed_cells(text, binding);
    let (cells, head, tail) = aside_shown(aside);
    let at = columns_at.0.max(keyed + ANNOTATION_GAP);
    if !aside.is_empty() && at + cells <= columns {
        let after = at + cells + ANNOTATION_GAP;
        let row = candidate_row(text, binding, annotation, columns, columns_at.1.max(after));
        let aside = AsideAt {
            column: at,
            head,
            tail,
        };
        return (row, Some(aside));
    }
    let room = columns.saturating_sub(cells + ANNOTATION_GAP);
    if !aside.is_empty() && matched && room >= NAME_FEWEST {
        let (shown, cut) = cut_to(text, room);
        let shown = before_a_part_of_a_site(text, shown);
        let used = cells_of(shown) + usize::from(cut == CUT);
        let row = CandidateRow {
            text: shown.len(),
            text_cut: cut == CUT,
            binding: None,
            annotation: None,
        };
        let aside = AsideAt {
            column: used + ANNOTATION_GAP,
            head,
            tail,
        };
        return (row, Some(aside));
    }
    (candidate_row(text, binding, "", columns, columns), None)
}

/// `shown`, the start of `text` that a cut leaves, without the part of a site it would end in: a
/// web address's host and port show whole or not at all, as a part of them can read as another
/// site's (ADR 0313, "A site is never cut, as amended").
fn before_a_part_of_a_site<'a>(text: &'a str, shown: &'a str) -> &'a str {
    let scheme = ["https://", "http://"]
        .into_iter()
        .find(|scheme| text.starts_with(scheme));
    let Some(start) = scheme.map(str::len) else {
        return shown;
    };
    let end = text[start..]
        .find(['/', '?', '#', '\\'])
        .map_or(text.len(), |end| start + end);
    if shown.len() > start && shown.len() < end {
        &text[..start]
    } else {
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ASIDE_MOST, AsideAt, CandidateRow, MIN_ANNOTATION, annotation_column, aside_columns,
        aside_row, candidate_row,
    };
    use crate::minibuffer::cells_of;

    const DOC: &str = "Save the current buffer to its file";

    #[test]
    fn an_address_s_site_shows_whole_or_not_at_all_at_every_width() {
        const SITE: &str = "bank.example.evil.example:8443";
        let address = format!("https://{SITE}/a/long/path");
        for columns in 0..60 {
            let row = candidate_row(&address, "", "", columns, columns);
            let shown = &address[..row.text];
            assert!(cells_of(shown) + usize::from(row.text_cut) <= columns);
            assert!(
                shown.contains(SITE) || !shown.contains("bank"),
                "{columns}: {shown}"
            );
        }
        let at = |columns| &address[..candidate_row(&address, "", "", columns, columns).text];
        assert_eq!(
            at("https://".len() + SITE.len() + 1),
            format!("https://{SITE}")
        );
        assert_eq!(at("https://".len() + SITE.len()), "https://");
        // Other text is cut where the row ends.
        assert_eq!(candidate_row("save-some-buffers", "", "", 6, 6).text, 5);
    }

    #[test]
    fn annotations_start_at_one_column_after_the_longest_text_and_binding() {
        let rows = [
            ("undo", "C-z"),
            ("save-buffer", "C-x C-s"),
            ("recover-session", ""),
        ];
        // `save-buffer (C-x C-s)` is 21 cells, and 2 more before the annotation.
        assert_eq!(annotation_column(rows, 100), 23);
        assert_eq!(annotation_column(rows, 30), 15, "at most halfway");
        assert_eq!(annotation_column([], 100), 2);
    }

    #[test]
    fn a_wide_row_shows_all_with_the_annotation_at_the_column() {
        let row = candidate_row("save-buffer", "C-x C-s", DOC, 80, 30);
        assert_eq!(row.binding, Some(12));
        assert_eq!(row.annotation, Some((30, DOC.len(), false)));
        assert_eq!((row.text, row.text_cut), ("save-buffer".len(), false));
        // A row whose text reaches past the column starts its annotation further on.
        let row = candidate_row("save-buffer", "C-x C-s", DOC, 80, 10);
        assert_eq!(row.annotation.map(|(at, ..)| at), Some(23));
    }

    #[test]
    fn a_narrow_row_cuts_the_annotation_then_drops_it_then_the_binding_then_cuts_the_text() {
        // 11 + 1 + 9 + 2 = 23 cells before the annotation.
        let row = candidate_row("save-buffer", "C-x C-s", DOC, 23 + MIN_ANNOTATION, 0);
        let (column, bytes, cut) = row.annotation.unwrap();
        assert!(cut && column == 23 && column + bytes + 1 == 23 + MIN_ANNOTATION);
        let row = candidate_row("save-buffer", "C-x C-s", DOC, 23 + MIN_ANNOTATION - 1, 0);
        assert_eq!((row.annotation, row.binding), (None, Some(12)));
        let row = candidate_row("save-buffer", "C-x C-s", DOC, 20, 0);
        assert_eq!((row.binding, row.text, row.text_cut), (None, 11, false));
        let row = candidate_row("save-buffer", "C-x C-s", DOC, 6, 0);
        assert_eq!((row.text, row.text_cut), (5, true));
    }

    #[test]
    fn a_short_annotation_shows_whole_where_it_fits() {
        let row = candidate_row("undo", "", "Undo", 10, 0);
        assert_eq!(row.annotation, Some((6, 4, false)));
        assert_eq!(candidate_row("undo", "", "Undo", 9, 0).annotation, None);
    }

    #[test]
    fn control_and_bidi_characters_are_measured_as_the_escapes_drawn() {
        // A name or a summary with a line break or a bidi control is drawn as escapes, as the
        // echo area's text is, and laid out in their cells, so nothing else moves under it.
        let text = "evil\n\u{202E}name";
        assert!(cells_of(text) > text.chars().count());
        let row = candidate_row(text, "", "note\u{202E}", 40, 0);
        let (at, _, _) = row.annotation.unwrap();
        assert!(at >= cells_of(text) + 2);
    }

    #[test]
    fn wide_clusters_are_cut_whole() {
        let row = candidate_row("日本語のコマンド", "", "", 7, 0);
        assert_eq!((row.text, row.text_cut), ("日本語".len(), true));
    }

    const SAID: &str = "done · Fixed the parser";

    #[test]
    fn asides_start_where_annotations_would_and_annotations_after_the_widest() {
        assert_eq!(aside_columns(13, ["weather", "weather-site"]), (13, 27));
        // A long one counts as cut.
        let long = "a-repository-with-a-name-this-long";
        assert_eq!(aside_columns(13, [long]), (13, 13 + ASIDE_MOST + 2));
        let (row, aside) = aside_row(("rain-parser", "", "weather", SAID), 80, (13, 27), false);
        assert_eq!(
            aside,
            Some(AsideAt {
                column: 13,
                head: 7,
                tail: 7
            })
        );
        assert_eq!(row.annotation, Some((27, SAID.len(), false)));
        assert_eq!((row.text, row.text_cut), ("rain-parser".len(), false));
        // A name past the column pushes its aside, and its annotation, further on.
        let (row, aside) = aside_row(("a-longer-name", "", "weather", SAID), 80, (10, 19), false);
        assert_eq!(aside.map(|at| at.column), Some(15));
        assert_eq!(row.annotation.map(|(at, ..)| at), Some(24));
    }

    #[test]
    fn a_long_aside_is_cut_in_its_middle() {
        let long = "a-repository-with-a-name-this-long";
        let (_, aside) = aside_row(("x", "", long, ""), 80, (3, 25), false);
        let AsideAt { head, tail, .. } = aside.unwrap();
        assert!(head < tail);
        assert_eq!(
            cells_of(&long[..head]) + 1 + cells_of(&long[tail..]),
            ASIDE_MOST
        );
        assert!(long[..head].starts_with("a-repo") && long[tail..].ends_with("-long"));
    }

    #[test]
    fn a_narrow_row_cuts_the_annotation_then_drops_the_aside_then_cuts_the_text() {
        let at = |columns, matched| {
            aside_row(
                ("rain-parser", "", "weather", SAID),
                columns,
                (13, 22),
                matched,
            )
        };
        // The annotation is cut, then goes.
        let (row, aside) = at(22 + MIN_ANNOTATION, false);
        assert!(row.annotation.is_some_and(|(_, _, cut)| cut) && aside.is_some());
        let (row, aside) = at(22 + MIN_ANNOTATION - 1, false);
        assert!(row.annotation.is_none() && aside.is_some());
        // The aside goes where it does not fit whole.
        assert!(at(20, false).1.is_some());
        let (row, aside) = at(19, false);
        assert!(aside.is_none() && (row.text, row.text_cut) == ("rain-parser".len(), false));
        // One that matched what is typed stays while the text keeps 16 cells, cut first.
        let name = "a-session-with-a-long-name";
        let (row, aside) = aside_row((name, "", "weather", SAID), 30, (13, 22), true);
        assert_eq!((row.text, row.text_cut), (20, true));
        assert_eq!(aside.map(|at| at.column), Some(23));
        let (row, aside) = aside_row((name, "", "weather", SAID), 30, (13, 22), false);
        assert!(
            aside.is_none() && !row.text_cut,
            "else the text shows whole"
        );
        let (_, aside) = aside_row((name, "", "weather", SAID), 24, (13, 22), true);
        assert!(
            aside.is_none(),
            "fewer than 16 cells of the text would be left"
        );
    }

    proptest::proptest! {
        /// What a row with an aside shows fits its cells, and the parts keep their order.
        #[test]
        fn prop_an_aside_row_fits(
            text in "[a-z日-]{0,30}",
            aside in "[a-z-]{0,30}",
            annotation in "[a-z ]{0,60}",
            columns in 0usize..100,
            at in 0usize..60,
            matched: bool,
        ) {
            let widest = aside_columns(at, [aside.as_str()]).1;
            let (row, shown) = aside_row((&text, "", &aside, &annotation), columns, (at, widest), matched);
            let end = cells_of(&text[..row.text]) + usize::from(row.text_cut);
            proptest::prop_assert!(end <= columns || columns == 0 && end == 0);
            let mut end = end;
            if let Some(AsideAt { column, head, tail }) = shown {
                proptest::prop_assert!(column >= end + 2 && head <= tail);
                let cut = usize::from(head < tail);
                end = column + cells_of(&aside[..head]) + cut + cells_of(&aside[tail..]);
                proptest::prop_assert!(end <= columns);
            }
            if let Some((column, bytes, cut)) = row.annotation {
                proptest::prop_assert!(shown.is_some() && column >= end + 2);
                let shown = cells_of(&annotation[..bytes]) + usize::from(cut);
                proptest::prop_assert!(column + shown <= columns);
            }
        }

        /// What a row shows of a candidate fits its cells, and the parts keep their order.
        #[test]
        fn prop_a_candidate_row_fits(
            text in "[a-z日-]{0,30}",
            binding in "[A-Z -]{0,10}",
            annotation in "[a-z ]{0,60}",
            columns in 0usize..100,
            column in 0usize..60,
        ) {
            let CandidateRow { text: shown, text_cut, binding: at, annotation: note } =
                candidate_row(&text, &binding, &annotation, columns, column);
            let mut end = cells_of(&text[..shown]) + usize::from(text_cut);
            proptest::prop_assert!(end <= columns || columns == 0 && end == 0);
            if let Some(at) = at {
                proptest::prop_assert!(at > end - usize::from(text_cut));
                end = at + cells_of(&binding) + 2;
                proptest::prop_assert!(end <= columns);
            }
            if let Some((at, bytes, cut)) = note {
                proptest::prop_assert!(at >= end && at >= column);
                let shown = cells_of(&annotation[..bytes]) + usize::from(cut);
                proptest::prop_assert!(at + shown <= columns);
            }
        }
    }
}
