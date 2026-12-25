//! How wide a message's toast is and the rows it takes (ADR 0301, as amended): at most 420
//! points, and as many rows as its text needs in its anchor, made as even as they can be. In a
//! narrow anchor what is at point keeps to 40% of the columns, and an error and oso's own words
//! to half, before they take another row. Either way `LEAST` columns stay the floor. A path that
//! no row holds is its last name after `…/`; `*Messages*` has the message whole.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use std::ops::Range;

use super::cells_of;
use super::place::Room;
use oso_core::display_map::text_clusters;
use oso_core::editor::Status;

/// What a path's directories are shown as where no row holds it.
const DIRECTORIES: &str = "…/";

/// A text laid out in rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Rows {
    /// The text shown, its long paths short.
    pub(super) text: String,
    /// Each row's bytes of it.
    pub(super) spans: Vec<Range<usize>>,
    /// Whether text is left out after the last row.
    pub(super) cut: bool,
    /// The widest row's cells.
    pub(super) widest: usize,
}

/// How wide a toast's text may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Width {
    /// Half its anchor: an error's, and the keys tell's.
    Half,
    /// 40%: what is at point, which is not oso's own words.
    Narrow,
    /// Half, in rows as even as they can be: oso's own words.
    Own,
}

/// How wide a message's toast of `status`' echo line may be.
pub(super) fn width_of(status: &Status) -> Width {
    if status.echo_error {
        Width::Half
    } else if status.echo_is_at_point() {
        Width::Narrow
    } else {
        Width::Own
    }
}

/// `text`'s rows in a toast with `room`, after a mark of `taken` cells, as wide as `width`
/// lets it be. Rows that hold it whole are made as even as they can be, but an error's.
pub(super) fn rows(text: &str, taken: usize, room: Room, width: Width) -> Rows {
    let columns = match width {
        Width::Half | Width::Own => room.half,
        Width::Narrow => room.narrow,
    };
    let text = short_paths(text, columns);
    // Only what the rows can hold is looked at, however long the message.
    let pieces = Pieces::of(&text, room.rows * (columns + 1));
    let mut wrapped = pieces.wrap((columns, room.rows), taken);
    if width != Width::Half && !wrapped.cut && wrapped.spans.len() > 1 {
        wrapped = pieces.even(taken, (columns, room.rows), wrapped);
    }
    let Wrapped { spans, cut, widest } = wrapped;
    Rows {
        text,
        spans,
        cut,
        widest,
    }
}

/// `text` with each path that a row of `columns` cells does not hold as its last name after
/// [`DIRECTORIES`].
fn short_paths(text: &str, columns: usize) -> String {
    let mut shown = String::with_capacity(text.len());
    for word in text.split_inclusive(' ') {
        match last_name(word).filter(|_| cells_of(word.trim_end()) > columns) {
            Some((before, name)) => shown.extend([before, DIRECTORIES, name]),
            None => shown.push_str(word),
        }
    }
    shown
}

/// What is before the path that `word` is, a quote or a bracket, and the path's last name with
/// what follows it: `None` for a word that is no path from the root or the home directory, or
/// one with no directory to leave out.
fn last_name(word: &str) -> Option<(&str, &str)> {
    let path = word.trim_start_matches(['"', '\'', '`', '(', '[', '<']);
    if !(path.starts_with('/') || path.starts_with("~/")) {
        return None;
    }
    let named = path
        .trim_end()
        .trim_end_matches(['/', '"', '\'', '`', ')', ']', '>', ':', ',']);
    let at = named.rfind('/').filter(|&at| at > 0)?;
    Some((&word[..word.len() - path.len()], &path[at + 1..]))
}

/// A text's clusters: its bytes, its cells, and whether it is a space a row may end after.
struct Piece {
    bytes: Range<usize>,
    cells: usize,
    space: bool,
}

/// A text's clusters as far as its rows can hold them, and whether there are more.
struct Pieces {
    pieces: Vec<Piece>,
    more: bool,
}

/// [`Rows`] without their text.
struct Wrapped {
    spans: Vec<Range<usize>>,
    cut: bool,
    widest: usize,
}

impl Pieces {
    /// Those of `text` in its first `most` cells, and one past them.
    fn of(text: &str, most: usize) -> Self {
        let mut seen = 0;
        let pieces: Vec<Piece> = text_clusters(text, 0)
            .take_while(|cluster| {
                let fits = seen <= most;
                seen += cluster.cells;
                fits
            })
            .map(|cluster| Piece {
                bytes: cluster.offset..cluster.offset + cluster.text.len(),
                cells: cluster.cells,
                space: cluster.text == " ",
            })
            .collect();
        let looked = pieces.last().map_or(0, |piece| piece.bytes.end);
        Self {
            more: looked < text.len(),
            pieces,
        }
    }

    fn cells(&self, row: &Range<usize>) -> usize {
        self.pieces[row.clone()].iter().map(|p| p.cells).sum()
    }

    /// `wrapped`, the whole text in rows of `columns` cells, in the fewest columns that still
    /// hold it whole in as many rows, and each word a row holds on one: the narrowest found by
    /// halving, as a row that holds more never needs more rows.
    fn even(&self, taken: usize, (columns, most): (usize, usize), wrapped: Wrapped) -> Wrapped {
        let words = self.pieces.split(|piece| piece.space);
        let longest = words.map(|word| word.iter().map(|p| p.cells).sum::<usize>());
        let least = longest.max().unwrap_or(0).clamp(1, columns.max(1));
        let (mut low, mut high, mut best) = (least, columns, wrapped);
        while low < high {
            let middle = low + (high - low) / 2;
            let tried = self.wrap((middle, most), taken);
            if !tried.cut && tried.spans.len() <= best.spans.len() {
                high = middle;
                best = tried;
            } else {
                low = middle + 1;
            }
        }
        best
    }

    /// The text in rows of at most `columns` cells, the first after `taken` cells, each ending
    /// after its last space where a word would not fit, and at most `most`. The space after a
    /// word that ends a row is on neither row. A last row that leaves text out keeps a cell for
    /// `…`.
    fn wrap(&self, (columns, most): (usize, usize), taken: usize) -> Wrapped {
        let pieces = &self.pieces;
        let width = |row: usize| columns.saturating_sub(if row == 0 { taken } else { 0 });
        let mut rows: Vec<Range<usize>> = Vec::new();
        let mut next = 0;
        while next < pieces.len() && rows.len() < most {
            let (first, mut end, mut used, mut after_space) = (next, next, 0, None);
            while end < pieces.len() && used + pieces[end].cells <= width(rows.len()) {
                used += pieces[end].cells;
                end += 1;
                if pieces[end - 1].space {
                    after_space = Some(end);
                }
            }
            let mut skipped = 0;
            if end < pieces.len() && rows.len() + 1 < most {
                if pieces[end].space && end > first {
                    skipped = 1;
                } else {
                    // A word that would not fit goes to the next row, where there is one.
                    end = after_space.filter(|&at| at > first).unwrap_or(end);
                }
            }
            // A cluster wider than the row goes in anyway, cut by the pane.
            end = end.max(first + 1);
            rows.push(first..end);
            next = end + skipped;
        }
        let cut = next < pieces.len() || self.more;
        let count = rows.len();
        if let Some(last) = rows.last_mut().filter(|_| cut) {
            // Room for `…` on the last row.
            while last.end > last.start + 1 && self.cells(last) + 1 > width(count - 1) {
                last.end -= 1;
            }
        }
        let cells = rows.iter().enumerate().map(|(index, row)| {
            self.cells(row)
                + if index == 0 { taken } else { 0 }
                + usize::from(cut && index + 1 == count)
        });
        Wrapped {
            widest: cells.max().unwrap_or(0),
            spans: (rows.iter())
                .map(|row| pieces[row.start].bytes.start..pieces[row.end - 1].bytes.end)
                .collect(),
            cut,
        }
    }
}

#[cfg(test)]
mod tests {
    use oso_core::frame::CellRect;

    use super::*;

    /// An anchor of 20 rows of 80 columns: 38 cells a row at half, 30 at 40%.
    const ANCHOR: CellRect = CellRect {
        row: 1,
        column: 0,
        rows: 20,
        columns: 80,
    };

    fn room(anchor: CellRect) -> Room {
        Room::on_grid(anchor, usize::MAX, usize::MAX)
    }

    /// Its rows' text, and the widest row's cells.
    fn shown(text: &str, width: Width) -> (Vec<&str>, bool, usize) {
        let rows = rows(text, 0, room(ANCHOR), width);
        let said = rows.spans.iter().map(|row| &text[row.clone()]).collect();
        (said, rows.cut, rows.widest)
    }

    #[test]
    fn rows_are_as_even_as_they_can_be_but_an_errors() {
        let text = "one two three four five six seven eight nine ten eleven";
        let (rows, cut, widest) = shown(text, Width::Own);
        assert_eq!(
            rows,
            ["one two three four five six", "seven eight nine ten eleven"]
        );
        assert!(!cut);
        assert_eq!(widest, 27, "no wider than the even rows need");
        assert_eq!(shown(text, Width::Narrow).0, rows, "what is at point alike");
        let (half, _, widest) = shown(text, Width::Half);
        assert_eq!(half[0], "one two three four five six seven ");
        assert_eq!(widest, 34, "an error's as before");
    }

    #[test]
    fn one_row_stays_one_row() {
        assert_eq!(
            shown("Saved a.txt", Width::Own),
            (vec!["Saved a.txt"], false, 11)
        );
        let row = "a message of thirty cells, yes";
        assert_eq!(shown(row, Width::Own).0, [row]);
    }

    /// In an anchor too narrow for 420 points: 38 cells at half, 30 at 40%.
    #[test]
    fn owns_words_take_half_before_another_row_and_what_is_at_point_does_not() {
        let text = "one two three four five six seven";
        assert_eq!(shown(text, Width::Own), (vec![text], false, 33));
        assert_eq!(shown(text, Width::Narrow).0.len(), 2);
        let text =
            "config.toml asks to load an extension of your own: M-x trust-extension to allow";
        let (rows, cut, _) = shown(text, Width::Own);
        assert_eq!((rows.len(), cut), (3, false));
        let (at_point, cut, widest) = shown(text, Width::Narrow);
        assert!(!cut && at_point.len() >= 3 && widest <= 30, "{at_point:?}");
    }

    #[test]
    fn a_row_ends_after_a_word_that_fills_it_and_none_starts_with_its_space() {
        let word = "x".repeat(38);
        let text = format!("{word} and more");
        let (rows, cut, widest) = shown(&text, Width::Half);
        assert_eq!(
            (rows, cut, widest),
            (vec![&word[..], "and more"], false, 38)
        );
    }

    #[test]
    fn even_rows_break_no_word_that_a_row_holds() {
        let text = format!("a b {} c d e f g h i j k l", "x".repeat(29));
        let (rows, _, _) = shown(&text, Width::Own);
        assert!(
            rows.iter().any(|row| row.contains(&"x".repeat(29))),
            "{rows:?}"
        );
    }

    #[test]
    fn a_narrow_anchor_has_the_floor_as_before() {
        for columns in [20, 40, 60, 61] {
            let anchor = CellRect { columns, ..ANCHOR };
            let room = room(anchor);
            assert_eq!(room.narrow, room.half, "{columns}");
        }
        let wide = CellRect {
            columns: 117,
            ..ANCHOR
        };
        let room = room(wide);
        assert_eq!((room.narrow, room.half), (44, 56));
    }

    #[test]
    fn evening_finds_the_narrowest_that_holds_it_in_as_many_rows() {
        let text = "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk";
        let (rows, cut, widest) = shown(text, Width::Own);
        assert_eq!((rows.len(), cut), (2, false));
        let pieces = Pieces::of(text, usize::MAX - 1);
        let narrower = pieces.wrap((widest - 1, 9), 0);
        assert!(narrower.spans.len() > 2, "a cell less takes another row");
    }
}
