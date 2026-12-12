//! What the UI keeps of a terminal's screen (ADR 0120, Q4): every visible row, as oso-render
//! draws it, merged from the rows each snapshot says changed. A row gets a new generation when
//! it changes, so the renderer shapes only rows that did. The mouse's selection is kept here
//! too (step 4b-2): its cells are drawn `SELECTED`, it follows its text while output scrolls,
//! and output into it, or a new size, clears it. While the view is scrolled back, it keeps the
//! live screen's rows its terminal read for a hosted session (ADR 0121, Q6 as amended), with a
//! generation of their own.
//!
//! Must not depend on: `app` or the terminal's thread. A snapshot is read here and given back
//! by the caller.

use std::ops::Range;

use oso_platform::process::pty::Size;
use oso_render::{GridCell, GridCursor, GridCursorShape, GridRow, GridStyle};
use oso_term::{Cursor, CursorShape, Link, Modes, Row, Snapshot};

use super::colors;
use super::selection::{Selection, Spot};

/// One kept row.
#[derive(Default)]
struct Kept {
    generation: u64,
    cells: Vec<GridCell>,
    text: String,
    graphemes: Vec<(u16, Range<u32>)>,
    /// The row goes on in the next, soft-wrapped.
    wrapped: bool,
    /// Its OSC 8 links, in column order (ADR 0120, "OSC 52 writes and links, as amended").
    links: Vec<Link>,
    /// The columns its cells are marked selected in, and those cells' styles unmarked.
    selected: Option<Range<u16>>,
    unmarked: Vec<GridStyle>,
}

/// A terminal's screen as the UI last took it.
#[derive(Default)]
pub(crate) struct Grid {
    rows: Vec<Kept>,
    size: Option<Size>,
    /// The generation the next changed row takes.
    next: u64,
    cursor: Cursor,
    modes: Modes,
    /// Lines the view is scrolled back from the bottom.
    scrolled: usize,
    /// Lines in the scrollback.
    history: usize,
    selection: Option<Selection>,
    /// While the view is scrolled back, the live screen's last rows as its terminal last read
    /// them, for a hosted session's state (ADR 0121, Q6 as amended); `None` at the bottom.
    live: Option<Vec<String>>,
    /// The generation the live rows were kept at: moving the view does not raise it.
    live_generation: u64,
    /// A row's text, read again into the same string while a selection is checked.
    scratch: String,
}

impl Grid {
    /// Merges `snapshot`'s changed rows, cursor and modes in. A selection follows its text
    /// as output scrolls it, and is cleared by a new size or by output into a selected line.
    pub(crate) fn apply(&mut self, snapshot: &Snapshot) {
        let rows = usize::from(snapshot.size.rows);
        if self.size != Some(snapshot.size) {
            self.rows.truncate(rows);
            self.rows.resize_with(rows, Kept::default);
            self.size = Some(snapshot.size);
            // Rows the snapshot does not send again lose their marks too.
            if self.selection.take().is_some() {
                self.mark();
            }
        }
        for row in &snapshot.rows {
            if let Some(kept) = self.rows.get_mut(usize::from(row.index)) {
                self.next += 1;
                fill(kept, row, self.next);
            }
        }
        self.cursor = snapshot.cursor;
        self.modes = snapshot.modes;
        self.scrolled = snapshot.scrolled;
        self.history = snapshot.history;
        if self.selection.is_some() {
            if self.written_into(snapshot) {
                self.selection = None;
            } else {
                self.note_selected_lines();
            }
            self.mark();
        }
    }

    /// Whether `snapshot` changed the text of a selected line on the screen. Only rows it
    /// sent, whose line is selected and known, are read, into one scratch string.
    fn written_into(&mut self, snapshot: &Snapshot) -> bool {
        let top = self.top();
        let Some(selection) = &self.selection else {
            return false;
        };
        snapshot.rows.iter().any(|row| {
            let index = usize::from(row.index);
            let line = top + index;
            let Some(kept) = self.rows.get(index).filter(|_| selection.knows(line)) else {
                return false;
            };
            row_text_into(kept, 0..usize::MAX, Reading::WHOLE, &mut self.scratch, None);
            selection.changed(line, &self.scratch)
        })
    }

    /// Keeps each selected line on the screen as it is now, the first time it is seen, and
    /// forgets the lines off it: the selection costs the rows shown, whatever its length.
    fn note_selected_lines(&mut self) {
        let shown = self.shown();
        let Some(selection) = &mut self.selection else {
            return;
        };
        let lines = selection.lines();
        let (first, last) = (
            (*lines.start()).max(shown.start),
            (*lines.end()).min(shown.end),
        );
        for line in first..last.saturating_add(1).min(shown.end) {
            if !selection.knows(line)
                && let Some(kept) = self.rows.get(line - shown.start)
            {
                row_text_into(kept, 0..usize::MAX, Reading::WHOLE, &mut self.scratch, None);
                selection.note(line, &self.scratch);
            }
        }
        selection.keep(&shown);
    }

    /// The lines of the scrollback the screen shows.
    fn shown(&self) -> Range<usize> {
        let top = self.top();
        top..top + self.rows.len()
    }

    /// The line of the scrollback the screen's top row shows.
    fn top(&self) -> usize {
        self.history.saturating_sub(self.scrolled)
    }

    /// Begins a selection at the screen's cell `row`, `column`, in place of any; it holds no
    /// cell until [`Grid::select_to`]. Returns whether a selection drawn went.
    pub(crate) fn select_from(&mut self, row: u16, column: u16) -> bool {
        let at = Spot {
            line: self.top() + usize::from(row),
            column,
        };
        self.selection = Some(Selection::new(at));
        self.mark()
    }

    /// Moves the selection's end to the screen's cell `row`, `column`. Returns whether that
    /// changed what is drawn.
    pub(crate) fn select_to(&mut self, row: u16, column: u16) -> bool {
        let top = self.top();
        let Some(selection) = &mut self.selection else {
            return false;
        };
        let to = Spot {
            line: top + usize::from(row),
            column,
        };
        if !selection.extend(to) {
            return false;
        }
        self.note_selected_lines();
        self.mark()
    }

    /// The selection's first and last cells, in reading order, if it holds any.
    pub(crate) fn selection_ends(&self) -> Option<(Spot, Spot)> {
        let selection = self.selection.as_ref().filter(|s| !s.is_empty())?;
        Some(selection.ends())
    }

    /// Drops the selection. Returns whether one was drawn.
    pub(crate) fn clear_selection(&mut self) -> bool {
        self.selection.take().is_some() && self.mark()
    }

    /// The selected cells' text: rows joined by line breaks, but for a row that soft-wraps
    /// into the next, and each row's trailing blanks dropped unless it wraps. Lines scrolled
    /// out of sight are left out. `None` with nothing selected. A drag's release enters copy
    /// mode with the cells as its region (ADR 0203), so only the tests read what it holds.
    #[cfg(test)]
    pub(crate) fn selection_text(&self) -> Option<String> {
        let selection = self.selection.as_ref().filter(|s| !s.is_empty())?;
        let (top, width) = (self.top(), self.width());
        let (lines, shown) = (selection.lines(), self.shown());
        let last = *lines.end();
        let mut text = String::new();
        for line in (*lines.start()).max(shown.start)..=last.min(shown.end.saturating_sub(1)) {
            let Some(kept) = self.rows.get(line - top) else {
                continue;
            };
            if let Some(columns) = selection.columns(line, width) {
                let columns = usize::from(columns.start)..usize::from(columns.end);
                let mut piece = String::new();
                let reading = Reading {
                    trim: !kept.wrapped,
                    conceal: true,
                };
                row_text_into(kept, columns, reading, &mut piece, None);
                text.push_str(&piece);
            }
            if line != last && !kept.wrapped {
                text.push('\n');
            }
        }
        Some(text)
    }

    /// How many lines' texts the selection keeps, for the tests of its cost.
    #[cfg(test)]
    pub(crate) fn selection_known(&self) -> usize {
        self.selection.as_ref().map_or(0, Selection::known)
    }

    /// The screen's width in cells.
    fn width(&self) -> u16 {
        self.size.map_or(0, |size| size.columns)
    }

    /// Marks each row's cells as the selection holds them, giving a row whose marks changed
    /// a new generation. Returns whether any did.
    fn mark(&mut self) -> bool {
        let (top, width) = (self.top(), self.width());
        let mut changed = false;
        for (index, kept) in self.rows.iter_mut().enumerate() {
            let wanted = (self.selection.as_ref()).and_then(|s| s.columns(top + index, width));
            if kept.selected == wanted {
                continue;
            }
            // The styles the marks covered come back as they were.
            let columns = |range: &Option<Range<u16>>| {
                range
                    .as_ref()
                    .map_or(0..0, |r| usize::from(r.start)..usize::from(r.end))
            };
            let old = columns(&kept.selected);
            let cells = kept.cells.get_mut(old).into_iter().flatten();
            for (cell, style) in cells.zip(kept.unmarked.drain(..)) {
                cell.style = style;
            }
            kept.unmarked.clear();
            let new = columns(&wanted);
            for cell in kept.cells.get_mut(new).into_iter().flatten() {
                kept.unmarked.push(cell.style);
                cell.style = cell.style.with(GridStyle::SELECTED);
            }
            kept.selected = wanted;
            self.next += 1;
            kept.generation = self.next;
            changed = true;
        }
        changed
    }

    /// Every row from the top, as oso-render takes them, into `out`.
    pub(crate) fn rows_into<'a>(&'a self, out: &mut Vec<GridRow<'a>>) {
        out.extend(self.rows.iter().map(|kept| GridRow {
            generation: kept.generation,
            cells: &kept.cells,
            text: &kept.text,
            graphemes: &kept.graphemes,
        }));
    }

    /// The cursor as drawn: none while the program hides it, hollow in a window that is not
    /// selected, or when the program asked for a hollow box.
    pub(crate) fn cursor(&self, selected: bool) -> Option<GridCursor> {
        if !self.cursor.visible || self.scrolled > 0 {
            return None;
        }
        let shape = match self.cursor.shape {
            CursorShape::Block | CursorShape::HollowBlock => GridCursorShape::Block,
            CursorShape::Bar => GridCursorShape::Bar,
            CursorShape::Underline => GridCursorShape::Underline,
        };
        Some(GridCursor {
            row: self.cursor.row,
            column: self.cursor.column,
            shape,
            hollow: !selected || self.cursor.shape == CursorShape::HollowBlock,
        })
    }

    /// The link whose cells hold the screen's cell `row`, `column`, if any.
    pub(crate) fn link_at(&self, row: u16, column: u16) -> Option<&Link> {
        let kept = self.rows.get(usize::from(row))?;
        kept.links
            .iter()
            .find(|link| link.columns.contains(&column))
    }

    /// The newest link on the screen: the last of the lowest row that holds one.
    pub(crate) fn newest_link(&self) -> Option<(u16, &Link)> {
        let (row, kept) =
            (self.rows.iter().enumerate().rev()).find(|(_, kept)| !kept.links.is_empty())?;
        Some((u16::try_from(row).ok()?, kept.links.last()?))
    }

    /// Whether any row on the screen holds a link.
    pub(crate) fn shows_links(&self) -> bool {
        self.rows.iter().any(|kept| !kept.links.is_empty())
    }

    /// The cursor's cell, whether the program shows it or not, for the input method's
    /// preedit and candidate window (ADR 0120, Input).
    pub(crate) fn cursor_cell(&self) -> (u16, u16) {
        (self.cursor.row, self.cursor.column)
    }

    pub(crate) fn modes(&self) -> Modes {
        self.modes
    }

    /// Lines the view is scrolled back from the bottom.
    pub(crate) fn scrolled(&self) -> usize {
        self.scrolled
    }

    pub(crate) fn history(&self) -> usize {
        self.history
    }

    /// How many rows the screen has.
    pub(crate) fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Whether row `index` goes on in the next, soft-wrapped.
    pub(crate) fn row_wraps(&self, index: usize) -> bool {
        self.rows.get(index).is_some_and(|kept| kept.wrapped)
    }

    pub(crate) fn size(&self) -> Option<Size> {
        self.size
    }

    /// Merges `snapshot` in, as [`Grid::apply`] does, and keeps the live rows it carried,
    /// taking them from it: what the UI does with each snapshot it takes.
    pub(crate) fn merge(&mut self, snapshot: &mut Snapshot) {
        self.apply(snapshot);
        self.keep_live(snapshot.live.take());
    }

    /// Keeps the live rows a snapshot carried, which raises the generation and the live rows'
    /// own when they differ from those kept. At the bottom none are kept: the rows are the live
    /// screen. Its view's scroll is the last snapshot's, so it follows [`Grid::apply`].
    fn keep_live(&mut self, live: Option<Vec<String>>) {
        if self.scrolled == 0 {
            self.live = None;
            return;
        }
        if let Some(live) = live
            && self.live.as_ref() != Some(&live)
        {
            self.next += 1;
            self.live_generation = self.next;
            self.live = Some(live);
        }
    }

    /// The generation the live rows were last kept at, which only they raise: the feed's
    /// number while the view is scrolled back, so that moving the view sends nothing. It is
    /// one of [`Grid::generation`]'s values, so it never equals one the feed saw at the bottom
    /// before the view left it.
    pub(crate) fn live_generation(&self) -> u64 {
        self.live_generation
    }

    /// While the view is scrolled back, the live screen's last rows, if its terminal read them.
    pub(crate) fn live_rows(&self) -> Option<&[String]> {
        self.live.as_deref()
    }

    /// Raised by every row that changes, and by the live rows read while scrolled back: the
    /// same number means the same rows.
    pub(crate) fn generation(&self) -> u64 {
        self.next
    }

    /// Each row's text from the top, trailing blanks dropped, for agent sessions' rules
    /// (ADR 0121).
    pub(crate) fn row_texts(&self) -> Vec<String> {
        (0..self.rows.len())
            .filter_map(|index| self.row_text(index))
            .collect()
    }

    /// The text of row `index`, trailing blanks dropped, for the dev socket's state, agent
    /// sessions, and the agent channel's `text` where the person allowed it (ADR 0120, Q16;
    /// ADR 0121). One pass over the cells and the clusters, which come in column order, so a
    /// row of clusters costs its length and not its length times their count.
    pub(crate) fn row_text(&self, index: usize) -> Option<String> {
        let mut text = String::new();
        row_text_into(
            self.rows.get(index)?,
            0..usize::MAX,
            Reading::WHOLE,
            &mut text,
            None,
        );
        Some(text)
    }

    /// As [`Grid::row_texts`], each row with the style of each of its characters, in order:
    /// a cluster's characters each take its cell's. For what a hosted session's input box
    /// holds, which a dim placeholder does not (ADR 0248).
    pub(crate) fn row_texts_styled(&self) -> Vec<(String, Vec<GridStyle>)> {
        (self.rows.iter())
            .map(|kept| {
                let (mut text, mut styles) = (String::new(), Vec::new());
                let reading = Reading::WHOLE;
                row_text_into(kept, 0..usize::MAX, reading, &mut text, Some(&mut styles));
                (text, styles)
            })
            .collect()
    }
}

/// How a row's text is read.
#[derive(Clone, Copy)]
struct Reading {
    /// Drop the trailing blanks.
    trim: bool,
    /// Read a concealed cell (SGR 8) as a blank, as it is drawn, so a copy holds only what
    /// the person saw.
    conceal: bool,
}

impl Reading {
    /// Every cell's text as the program wrote it, trailing blanks dropped.
    const WHOLE: Reading = Reading {
        trim: true,
        conceal: false,
    };
}

/// The text of `kept`'s cells in `columns` into `text`, emptied first, read as `reading`
/// says. One pass over the cells and the clusters, which come in column order, so a row of
/// clusters costs its length and not its length times their count. A range that begins on a
/// wide character's second column takes the character. `styles`, if given, is emptied and
/// gets the style of each character `text` gets, in order.
fn row_text_into(
    kept: &Kept,
    columns: Range<usize>,
    reading: Reading,
    text: &mut String,
    mut styles: Option<&mut Vec<GridStyle>>,
) {
    let end = columns.end.min(kept.cells.len());
    let mut start = columns.start.min(end);
    if start > 0
        && kept.cells[start..end]
            .first()
            .is_some_and(|cell| cell.style.contains(GridStyle::WIDE_SPACER))
    {
        start -= 1;
    }
    text.clear();
    text.reserve(end - start);
    if let Some(styles) = styles.as_deref_mut() {
        styles.clear();
    }
    let mut clusters = kept.graphemes.iter().peekable();
    for (column, cell) in kept.cells[start..end].iter().enumerate() {
        let column = start + column;
        // A cluster before this column was a cell passed over.
        while clusters
            .next_if(|(at, _)| usize::from(*at) < column)
            .is_some()
        {}
        if cell.style.contains(GridStyle::WIDE_SPACER) {
            continue;
        }
        let before = text.len();
        if reading.conceal && cell.style.contains(GridStyle::HIDDEN) {
            clusters.next_if(|(at, _)| usize::from(*at) == column);
            text.push(' ');
        } else {
            match clusters.next_if(|(at, _)| usize::from(*at) == column) {
                Some((_, range)) => text.push_str(
                    kept.text
                        .get(range.start as usize..range.end as usize)
                        .unwrap_or_default(),
                ),
                None => text.push(if cell.ch == '\0' { ' ' } else { cell.ch }),
            }
        }
        if let Some(styles) = styles.as_deref_mut() {
            let pushed = text[before..].chars().count();
            styles.extend(std::iter::repeat_n(cell.style, pushed));
        }
    }
    if reading.trim {
        let kept_len = text.trim_end().len();
        text.truncate(kept_len);
        if let Some(styles) = styles {
            styles.truncate(text.chars().count());
        }
    }
}

/// Puts `row` into `kept`, keeping its allocations.
fn fill(kept: &mut Kept, row: &Row, generation: u64) {
    kept.generation = generation;
    kept.cells.clear();
    kept.cells.extend(row.cells.iter().map(|cell| GridCell {
        ch: cell.ch,
        fg: colors::color(cell.fg),
        bg: colors::color(cell.bg),
        underline_color: colors::color(cell.underline_color),
        style: colors::style(cell),
    }));
    kept.text.clear();
    kept.text.push_str(&row.text);
    kept.graphemes.clear();
    kept.graphemes.extend(row.graphemes.iter().cloned());
    kept.wrapped = row.wrapped;
    kept.links.clone_from(&row.links);
    // A link's cells are underlined, where the program drew no line of its own.
    for link in &row.links {
        let columns = usize::from(link.columns.start)..usize::from(link.columns.end);
        for cell in kept.cells.get_mut(columns).into_iter().flatten() {
            if !cell.style.contains(GridStyle::DOUBLE_UNDERLINE) {
                cell.style = cell.style.with(GridStyle::UNDERLINE);
            }
        }
    }
    // Fresh cells hold no marks; `Grid::mark` puts them back.
    kept.selected = None;
    kept.unmarked.clear();
}

#[cfg(test)]
mod tests {
    use oso_platform::process::pty::Size;
    use oso_render::{GridColor, GridCursorShape, GridRow, GridStyle};
    use oso_term::{Cell, Color, Cursor, CursorShape, Modes, Row, Snapshot};

    use super::Grid;

    fn size(rows: u16, columns: u16) -> Size {
        Size {
            rows,
            columns,
            width: 0,
            height: 0,
        }
    }

    fn row(index: u16, text: &str) -> Row {
        Row {
            index,
            cells: text
                .chars()
                .map(|ch| Cell {
                    ch,
                    fg: Color::Indexed(1),
                    ..Cell::default()
                })
                .collect(),
            ..Row::default()
        }
    }

    fn snapshot(size: Size, rows: Vec<Row>) -> Snapshot {
        Snapshot {
            size,
            rows,
            cursor: Cursor {
                row: 1,
                column: 2,
                visible: true,
                blinking: false,
                shape: CursorShape::Bar,
            },
            modes: Modes::default(),
            echo_off: false,
            foreground_job: false,
            history: 0,
            scrolled: 0,
            events: Vec::new(),
            live: None,
            dropped_events: 0,
            copied: None,
        }
    }

    #[test]
    fn a_links_cells_are_underlined_found_and_the_newest_is_the_lowest_rows_last() {
        use oso_term::{Link, Underline};
        let link = |columns: std::ops::Range<u16>, target: &str| Link {
            columns,
            target: std::sync::Arc::from(target),
        };
        let mut first = row(0, "ab cd");
        first.links = vec![link(0..2, "https://a/"), link(3..5, "https://b/")];
        first.cells[3].underline = Underline::Double;
        let mut grid = Grid::default();
        assert!(!grid.shows_links());
        grid.apply(&snapshot(size(3, 5), vec![first, row(1, "plain")]));
        let mut rows: Vec<GridRow<'_>> = Vec::new();
        grid.rows_into(&mut rows);
        let underlined: Vec<bool> = (rows[0].cells.iter())
            .map(|cell| cell.style.contains(GridStyle::UNDERLINE))
            .collect();
        assert_eq!(
            underlined,
            [true, true, false, false, true],
            "a double line stays"
        );
        assert!(rows[0].cells[3].style.contains(GridStyle::DOUBLE_UNDERLINE));
        assert!(!rows[1].cells[0].style.contains(GridStyle::UNDERLINE));
        assert_eq!(grid.link_at(0, 1).map(|l| &*l.target), Some("https://a/"));
        assert_eq!(grid.link_at(0, 2), None);
        assert_eq!(grid.link_at(1, 0), None);
        let newest = grid
            .newest_link()
            .map(|(row, l)| (row, l.target.to_string()));
        assert_eq!(newest, Some((0, "https://b/".to_owned())));
        assert!(grid.shows_links());
        grid.apply(&snapshot(size(3, 5), vec![row(0, "gone!")]));
        assert!(
            !grid.shows_links(),
            "a row sent again without its links has none"
        );
    }

    fn generations(grid: &Grid) -> Vec<u64> {
        let mut rows: Vec<GridRow<'_>> = Vec::new();
        grid.rows_into(&mut rows);
        rows.iter().map(|row| row.generation).collect()
    }

    #[test]
    fn live_rows_are_kept_only_while_scrolled_back_and_raise_the_generation_when_they_differ() {
        let live = |rows: &[&str]| Some(rows.iter().map(|&row| row.to_owned()).collect());
        let mut grid = Grid::default();
        grid.apply(&snapshot(size(2, 4), vec![row(0, "a")]));
        grid.keep_live(live(&["x"]));
        assert_eq!(
            grid.live_rows(),
            None,
            "at the bottom the rows are the live screen"
        );
        let back = Snapshot {
            scrolled: 3,
            ..snapshot(size(2, 4), Vec::new())
        };
        grid.apply(&back);
        let before = grid.generation();
        grid.keep_live(live(&["❯ "]));
        assert_eq!(grid.live_rows(), Some(&["❯ ".to_owned()][..]));
        let read = grid.generation();
        assert!(read > before);
        assert_eq!(grid.live_generation(), read);
        let moved = Snapshot {
            scrolled: 5,
            ..snapshot(size(2, 4), vec![row(0, "old")])
        };
        grid.apply(&moved);
        grid.keep_live(None);
        assert!(grid.generation() > read, "the view's rows changed");
        assert_eq!(grid.live_generation(), read, "the live rows did not");
        grid.keep_live(live(&["❯ "]));
        grid.keep_live(None);
        assert_eq!(grid.live_generation(), read, "the same rows, or none read");
        assert_eq!(grid.live_rows(), Some(&["❯ ".to_owned()][..]));
        grid.apply(&snapshot(size(2, 4), Vec::new()));
        grid.keep_live(None);
        assert_eq!(grid.live_rows(), None, "back at the bottom");
    }

    #[test]
    fn a_rows_text_takes_its_clusters_in_one_pass_and_drops_trailing_blanks() {
        // "e\u{301}" at 0, a wide "日" at 1 with its spacer at 2, "u\u{308}" at 3, blanks after.
        let text = "e\u{301}u\u{308}";
        let mut row = row(0, "e日 u   ");
        row.cells[2].attrs = oso_term::Attrs::WIDE_SPACER;
        row.text = text.to_owned();
        row.graphemes = vec![(0, 0..3), (3, 3..6)];
        let mut grid = Grid::default();
        grid.apply(&snapshot(size(1, 7), vec![row]));
        assert_eq!(grid.row_text(0).as_deref(), Some("e\u{301}日u\u{308}"));
    }

    #[test]
    fn a_rows_styles_go_with_its_characters_through_clusters_and_wide_cells() {
        use oso_term::Attrs;
        // An inverse cluster at 0, a faint wide "日" at 1 with its spacer at 2, a faint cluster
        // at 3, a plain blank at 4, then an inverse blank the trim drops.
        let mut row = row(0, "e日 u  x");
        row.cells[0].attrs = Attrs::INVERSE;
        row.cells[1].attrs = Attrs::DIM;
        row.cells[2].attrs = Attrs::WIDE_SPACER;
        row.cells[3].attrs = Attrs::DIM;
        row.cells[6].ch = ' ';
        row.cells[6].attrs = Attrs::INVERSE;
        row.text = "e\u{301}u\u{308}".to_owned();
        row.graphemes = vec![(0, 0..3), (3, 3..6)];
        let mut grid = Grid::default();
        grid.apply(&snapshot(size(1, 7), vec![row]));
        let styled = grid.row_texts_styled();
        let (text, styles) = &styled[0];
        assert_eq!(text, "e\u{301}日u\u{308}");
        assert_eq!(styles.len(), text.chars().count());
        let dim = |at: usize| styles[at].contains(GridStyle::DIM);
        let inverse = |at: usize| styles[at].contains(GridStyle::INVERSE);
        assert!(
            inverse(0) && inverse(1) && !dim(0),
            "the cluster's two characters"
        );
        assert!(
            dim(2) && !inverse(2),
            "the wide character, its spacer skipped"
        );
        assert!(dim(3) && dim(4), "the second cluster");
        assert_eq!(grid.row_text(0).as_deref(), Some(text.as_str()));
    }

    #[test]
    fn only_rows_that_changed_get_a_new_generation() {
        let mut grid = Grid::default();
        grid.apply(&snapshot(
            size(3, 4),
            vec![row(0, "ab"), row(1, "cd"), row(2, "")],
        ));
        let first = generations(&grid);
        assert_eq!(first.len(), 3);
        grid.apply(&snapshot(size(3, 4), vec![row(1, "xy")]));
        let second = generations(&grid);
        assert_eq!(second[0], first[0]);
        assert_ne!(second[1], first[1]);
        assert_eq!(second[2], first[2]);
        let mut rows = Vec::new();
        grid.rows_into(&mut rows);
        assert_eq!(rows[1].cells[0].ch, 'x');
        assert_eq!(
            rows[1].cells[0].fg,
            GridColor::Face(oso_render::Face::TerminalColor1)
        );
    }

    #[test]
    fn a_new_size_keeps_as_many_rows() {
        let mut grid = Grid::default();
        grid.apply(&snapshot(size(3, 4), vec![row(0, "a")]));
        grid.apply(&snapshot(size(2, 4), vec![row(0, "b"), row(1, "c")]));
        assert_eq!(generations(&grid).len(), 2);
        // A row past the screen is ignored.
        grid.apply(&snapshot(size(2, 4), vec![row(5, "z")]));
        assert_eq!(generations(&grid).len(), 2);
    }

    #[test]
    fn the_cursor_is_the_programs_hollow_elsewhere_and_hidden_when_scrolled_back() {
        let mut grid = Grid::default();
        let mut taken = snapshot(size(3, 4), Vec::new());
        grid.apply(&taken);
        let cursor = grid.cursor(true).unwrap();
        assert_eq!((cursor.row, cursor.column), (1, 2));
        assert_eq!(cursor.shape, GridCursorShape::Bar);
        assert!(!cursor.hollow);
        assert!(grid.cursor(false).unwrap().hollow);
        taken.scrolled = 3;
        grid.apply(&taken);
        assert!(grid.cursor(true).is_none());
        taken.scrolled = 0;
        taken.cursor.visible = false;
        grid.apply(&taken);
        assert!(grid.cursor(true).is_none());
        // The input method still has its cell.
        assert_eq!(grid.cursor_cell(), (1, 2));
    }
}

#[cfg(test)]
mod selection_tests;
