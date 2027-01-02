//! Each tiled window's gutter (ADR 0097, ADR 0112): how wide line numbers and the sign column
//! make it, laying the frame out again when that changes, and the numbers and signs of the rows
//! in view, built each frame as the modeline's text is. The sign column, one cell at the
//! gutter's left, is there while a language server follows the buffer, before its first report
//! too, so the text does not move when one comes (ADR 0138, Q13), and in a buffer with a
//! breakpoint (ADR 0371). A review buffer's gutter shows
//! the files' line numbers, not its own, whether line numbers are on or not (ADR 0199): both
//! sides' in the unified stream, a pane's own side's in a pane. A transcript's gutter is the
//! margin that centres its text (ADR 0327, "The text's place, as amended"), and shows nothing.
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use std::fmt::Write as _;
use std::ops::Range;

use super::Editor;
use super::debugging::{LineMark, display_row};
use super::diagnostics::{line_sign, starts_in_view};
use super::peek::is_peek;
use super::reviews::Numbering;
use crate::buffer::Buffer;
use crate::diagnostic::Severity;
use crate::display_map::DisplaySnapshot;
use crate::frame;
use crate::frame::WindowRegions;
use crate::review::{Rows, Side};
use crate::window::{Screen, ScreenRow, Window, WindowId};

/// What a docked window's gutter shows on its text's first row: the composer's mark.
const COMPOSER_MARK: &str = "› ";

/// A docked window's gutter in `slot` (ADR 0170): the composer's mark, and none for a
/// request's line or the strip. The gutter's one owner, which the docks' layout asks.
pub(in crate::editor) fn dock_gutter(slot: crate::window::DockSlot) -> usize {
    match slot {
        crate::window::DockSlot::Composer => COMPOSER_MARK.chars().count(),
        crate::window::DockSlot::Request | crate::window::DockSlot::Strip => 0,
    }
}

/// The fewest digits the line-number column takes.
const MIN_DIGITS: usize = 3;

/// The gutter's rows in view, from the window's top: each a line's number, right-aligned
/// with a cell of space after it, or blank, and apart from the text, its sign if the gutter has a
/// sign column. Reused from frame to frame.
#[derive(Debug, Default)]
pub struct Gutter {
    text: String,
    rows: Vec<(Range<usize>, bool)>,
    signs: Vec<Option<Severity>>,
    marks: Vec<Option<LineMark>>,
    /// The lines in view on which diagnostics start, and their severities.
    starts: Vec<(usize, Severity)>,
    /// The lines in view with a breakpoint, or whose fold hides one, in order.
    broken: Vec<usize>,
    /// Those of them whose breakpoints were all not placed.
    refused: Vec<usize>,
}

impl Gutter {
    /// Each row's text, blank past the buffer's end and on the rows a line continues on, and
    /// whether it is the primary cursor's line.
    pub fn rows(&self) -> impl Iterator<Item = (&str, bool)> {
        self.rows
            .iter()
            .map(|(range, current)| (&self.text[range.clone()], *current))
    }

    /// Each row's sign, as [`Gutter::rows`]: the most severe diagnostic's that starts on the
    /// row's line, on its first row, hints left out (ADR 0138, Q2). Empty while the gutter has no
    /// sign column, which then is its first cell.
    pub fn signs(&self) -> &[Option<Severity>] {
        &self.signs
    }

    /// Each row's mark of the debugger, as [`Gutter::signs`]: on a line's first row, for the line and what
    /// a fold hides in it (ADR 0371).
    pub fn marks(&self) -> &[Option<LineMark>] {
        &self.marks
    }
}

/// The fewest columns line numbers take: [`MIN_DIGITS`] and a cell of space.
pub(super) const NARROWEST: usize = MIN_DIGITS + 1;

/// The columns line numbers take for a buffer of `lines` lines: its digits, at least 3, and a
/// cell of space.
fn columns_for(lines: usize) -> usize {
    digits_for(lines) + 1
}

/// The digits of the largest of `lines`, at least [`MIN_DIGITS`].
fn digits_for(lines: usize) -> usize {
    let mut digits = 1;
    let mut rest = lines / 10;
    while rest > 0 {
        digits += 1;
        rest /= 10;
    }
    digits.max(MIN_DIGITS)
}

/// The cell a pane's gutter keeps blank before its numbers, for the current hunk's bar
/// (ADR 0201).
const BAR_CELLS: usize = 1;

/// The columns a review buffer's gutter takes for `numbering` (ADR 0199): each side's number
/// as wide as `most`, the largest it is to show, with a cell of space after it, and a pane's
/// [`BAR_CELLS`] before.
fn review_columns(numbering: Numbering, most: u32) -> usize {
    let digits = digits_for(most as usize);
    match numbering {
        Numbering::Both => 2 * (digits + 1),
        Numbering::Side(_) => BAR_CELLS + digits + 1,
    }
}

/// Writes the files' numbers row `line` of a review buffer shows, `digits` wide each, into
/// `text`: blank for a row that shows no line of a side, and for a side the row has none of.
fn review_numbers(
    text: &mut String,
    (rows, numbering): (&Rows, Numbering),
    line: usize,
    digits: usize,
) {
    let row = rows.at(line);
    let number = |side| row.as_ref().and_then(|row| row.number_on(side));
    if let Numbering::Side(_) = numbering {
        let _ = write!(text, "{:BAR_CELLS$}", "");
    }
    let mut write = |number: Option<u32>| match number {
        Some(number) => {
            let _ = write!(text, "{number:>digits$} ");
        }
        None => {
            let _ = write!(text, "{:digits$} ", "");
        }
    };
    match numbering {
        Numbering::Both => {
            write(number(Side::Old));
            write(number(Side::New));
        }
        Numbering::Side(side) => write(number(side)),
    }
}

/// Writes a line's `number`, if it has one, at the right of `columns` cells but the last.
fn write_number(text: &mut String, number: Option<usize>, columns: usize) {
    if let Some(number) = number {
        let _ = write!(text, "{number:>0$} ", columns - 1);
    }
}

impl Editor {
    /// The gutter's columns for `window` as it is: the sign column's, then the line numbers'
    /// (ADR 0138).
    pub(super) fn gutter_columns(&self, window: &Window) -> usize {
        if let Some((_, slot)) = window.docked() {
            return dock_gutter(slot);
        }
        self.sign_columns(window) + self.number_columns(window) + self.text_margin(window)
    }

    /// The columns at the left of `window` that put a transcript's text in its middle (ADR 0327,
    /// "The text's place, as amended"): half of those past the text's limit and its wrap's mark,
    /// while its text is centred and wraps; else none. A transcript has no numbers or signs, so
    /// this is all of its gutter. It follows the window's width as the layout last gave it, so a
    /// layout that changes it lays out again (`Editor::lay_out`).
    pub(in crate::editor) fn text_margin(&self, window: &Window) -> usize {
        let shown = self.shown(window);
        if !self.session_text_centred()
            || window.docked().is_some()
            || !shown.is_native_session()
            || !shown.wraps()
        {
            return 0;
        }
        let (Some(most), Some(regions)) =
            (self.session_text_width(), self.frame.regions(window.id()))
        else {
            return 0;
        };
        regions.area().columns.saturating_sub(most + 1) / 2
    }

    /// The columns of `window`'s gutter with line numbers on, whatever the visual aids say, as
    /// `consult-goto-line` shows them while it reads (ADR 0233); a terminal, its copy, a web page
    /// and a picture have none.
    pub(super) fn numbered_gutter_columns(&self, window: &Window) -> usize {
        let shown = self.shown(window);
        if shown.drawn_as_terminal() || shown.is_page() || shown.is_viewed() {
            return self.gutter_columns(window);
        }
        let numbers = columns_for(shown.most_line_number());
        self.sign_columns(window) + self.number_columns(window).max(numbers)
    }

    /// The sign column's cell while a language server follows `window`'s buffer (ADR 0138) or it has
    /// a breakpoint or a program stands in it (ADR 0371), or none.
    fn sign_columns(&self, window: &Window) -> usize {
        let buffer = self.shown(window);
        let stopped =
            || (self.debug_rows_of(window.buffer())).is_some_and(|of| of.stopped.is_some());
        let shows = buffer.server().is_some() || !buffer.breakpoints().is_empty() || stopped();
        usize::from(shows && !buffer.is_terminal())
    }

    /// The columns of `window`'s line numbers: none with line numbers off, in a terminal or in
    /// what oso writes, and otherwise as its own buffer's line count needs (ADR 0112). They never
    /// narrow while it shows one buffer, so that a line count crossing a digit boundary back and forth, as a
    /// newline typed and deleted at 1000 lines, does not change the text area's width at each
    /// key, which would wrap its rows again (ADR 0104, ADR 0105).
    pub(super) fn number_columns(&self, window: &Window) -> usize {
        // A review's rows number the files' lines, line numbers on or off (ADR 0199).
        let own = if let Some((_, numbering, most)) = self.review_numbering(window.buffer()) {
            review_columns(numbering, most)
        } else {
            // A terminal's grid has no lines of the buffer's to number (ADR 0120), nor its copy
            // (ADR 0268), a web page (ADR 0206) or a picture (ADR 0231); what oso writes has rows,
            // no lines anyone counts (ADR 0097, as amended).
            let shown = self.shown(window);
            if !self.aids.line_numbers
                || shown.drawn_as_terminal()
                || shown.is_page()
                || shown.is_viewed()
                || shown.written_by_oso()
            {
                return 0;
            }
            columns_for(shown.most_line_number())
        };
        match window.gutter_floor() {
            Some((id, floor)) if id == window.buffer() => own.max(floor),
            _ => own,
        }
    }

    /// Lays the frame out again if the gutter's width changed, as when the line count gains
    /// a digit by an edit, a load or another buffer shown, or line numbers were turned on.
    /// Returns whether it did, so a frame is drawn.
    pub fn fit_gutter(&mut self) -> bool {
        // As the layout gives it: none in a window too narrow for it and a column of text.
        let size = self.frame.size();
        let changed = self.windows[..self.tiled_count()].iter().any(|window| {
            let Some(regions) = self.frame.regions(window.id()) else {
                return false;
            };
            let room = frame::FrameSize {
                rows: size.rows,
                columns: regions.area().columns,
            };
            frame::fitting_gutter(room, self.gutter_columns(window)) != regions.gutter.columns
        });
        if !changed {
            return false;
        }
        let before = self.frame.clone();
        // Within the command's budget: a narrower text area wraps the rows in view again,
        // and the rest waits for the job (ADR 0103).
        self.lay_out(size);
        self.frame != before
    }

    /// Fills in the gutter's rows in view of the tiled window `id`, as `screen` shows them
    /// ([`Editor::screen_of`]), reusing `gutter`'s room: none while it has no columns. A line's
    /// number and sign are on its first view row, and the rows it continues on stay blank
    /// (ADR 0100).
    pub fn gutter_into(&self, id: WindowId, screen: &Screen, gutter: &mut Gutter) {
        match self.window_in_tree(id) {
            Some((window, _, regions)) => {
                self.window_gutter_into((window, regions), screen, gutter)
            }
            None => self.gutter_of(None, None, screen, gutter),
        }
    }

    /// As [`Editor::gutter_into`], for `window` in `regions`, a tiled window or a peek
    /// (ADR 0263), as `screen` shows it ([`Editor::window_screen_into`]). A peek's marks no row
    /// as the cursor's, as it has none. None if it shows no buffer oso holds.
    pub fn window_gutter_into(
        &self,
        (window, regions): (&Window, WindowRegions),
        screen: &Screen,
        gutter: &mut Gutter,
    ) {
        let found = (self.buffer(window.buffer())).map(|buffer| (window, buffer, regions));
        self.gutter_of(found, None, screen, gutter);
    }

    /// As [`Editor::gutter_into`], for what the tiled window `id` draws: while `C-x b` previews
    /// behind it, the selected buffer's numbers in the stand-in's gutter, as
    /// [`Editor::drawn_screen_of`] shows its rows (ADR 0232).
    pub fn drawn_gutter_into(&self, id: WindowId, screen: &Screen, gutter: &mut Gutter) {
        // `M-y`'s entry put in: numbered as the text drawn (ADR 0233, PR F).
        if let Some((window, buffer, regions, display)) = self.insertion_window(id) {
            self.gutter_of(
                Some((window, buffer, regions)),
                Some(display),
                screen,
                gutter,
            );
            return;
        }
        // A recent file's lines behind `C-x b`'s float have none (ADR 0232, PR B).
        let found = self
            .drawn_window(id)
            .filter(|_| self.excerpt_name(id).is_none());
        self.gutter_of(found, None, screen, gutter);
    }

    /// The gutter of `found`, a window with the buffer it shows and its regions, of `drawn` in
    /// place of the buffer's text if given, which then shows no diagnostics' signs, as their
    /// places are the buffer's.
    fn gutter_of(
        &self,
        found: Option<(&Window, &Buffer, WindowRegions)>,
        drawn: Option<&DisplaySnapshot>,
        screen: &Screen,
        gutter: &mut Gutter,
    ) {
        gutter.text.clear();
        gutter.rows.clear();
        gutter.signs.clear();
        gutter.marks.clear();
        let Some((window, buffer, regions)) = found else {
            return;
        };
        let columns = regions.gutter.columns;
        if columns == 0 {
            return;
        }
        // A transcript's is a margin, with nothing in it (ADR 0327, as amended).
        if buffer.is_native_session() && window.docked().is_none() {
            return;
        }
        // A docked window's gutter is the composer's mark on its text's first row (ADR 0170).
        if window.docked().is_some() {
            for row in screen.in_view(regions.text.rows) {
                let start = gutter.text.len();
                if row.line == 0 && row.starts_line() {
                    gutter.text.push_str(COMPOSER_MARK);
                }
                gutter.rows.push((start..gutter.text.len(), false));
            }
            return;
        }
        let signs = self.sign_columns(window).min(columns);
        let numbers = columns - signs;
        let review =
            (self.review_numbering(window.buffer())).map(|(rows, numbering, _)| (rows, numbering));
        // Each side's digits, as `review_columns` made them, cut to the gutter the layout gave.
        let review_digits = review.map(|(_, numbering)| match numbering {
            Numbering::Both => (numbers / 2).saturating_sub(1),
            Numbering::Side(_) => numbers.saturating_sub(BAR_CELLS + 1),
        });
        let display = drawn.cloned().unwrap_or_else(|| buffer.drawn());
        // A peek has no cursor to mark (ADR 0263).
        let current = (!is_peek(window)).then(|| window.cursor_point(&display).row);
        gutter.starts.clear();
        let diagnostics = buffer
            .diagnostics()
            .filter(|_| signs > 0 && drawn.is_none());
        if let Some(diagnostics) = diagnostics {
            let view = (screen, regions.text.rows);
            starts_in_view(diagnostics, &display, view, &mut gutter.starts);
        }
        gutter.broken.clear();
        gutter.refused.clear();
        let stopped = (signs > 0 && drawn.is_none())
            .then(|| {
                self.debug_in_view(window, &display, screen.in_view(regions.text.rows), gutter)
            })
            .flatten();
        for row in screen.in_view(regions.text.rows) {
            let start = gutter.text.len();
            // A row's number is its buffer line's, as Emacs numbers a folded heading's row and
            // skips the lines it hides (ADR 0229); `row.line` counts display lines.
            let line = display.buffer_point(row.start).row;
            match (review, review_digits) {
                (Some(review), Some(digits)) if row.starts_line() && digits > 0 => {
                    review_numbers(&mut gutter.text, review, line, digits);
                }
                // A pane's row that goes on a line keeps its gutter blank, so that a band and
                // the current hunk's bar run on beside it (ADR 0201).
                (Some((_, Numbering::Side(_))), _) => {
                    let _ = write!(gutter.text, "{:numbers$}", "");
                }
                (Some(_), _) => {}
                _ if row.starts_line() && numbers > 0 => {
                    write_number(&mut gutter.text, buffer.line_number(line), numbers);
                }
                _ => {}
            }
            // A block's rows below the cursor's line are not that line's (ADR 0250).
            let on_current = Some(row.line) == current && row.block.is_none();
            gutter.rows.push((start..gutter.text.len(), on_current));
            if signs > 0 {
                let sign = (row.starts_line())
                    .then(|| line_sign(&gutter.starts, row.line))
                    .flatten();
                gutter.signs.push(sign);
                let has = |lines: &[usize]| lines.binary_search(&row.line).is_ok();
                let stands = stopped == Some(row.line);
                let mark = (row.starts_line())
                    .then(|| LineMark::of(has(&gutter.broken), has(&gutter.refused), stands))
                    .flatten();
                gutter.marks.push(mark);
            }
        }
    }

    /// Finds the breakpoints among `shown`, rows of `display` as `window` shows it, for `gutter`'s marks, and gives
    /// the line where a program stands, wherever that is (ADR 0371).
    fn debug_in_view(
        &self,
        window: &Window,
        display: &DisplaySnapshot,
        shown: &[ScreenRow],
        gutter: &mut Gutter,
    ) -> Option<usize> {
        let buffer = self.buffer(window.buffer())?;
        let debugged = self.debug_rows_of(window.buffer());
        let refused = debugged.map_or(&[][..], |rows| &rows.refused);
        let out = (&mut gutter.broken, &mut gutter.refused);
        breakpoints_in_view(buffer, display, (shown, refused), out);
        Some(display_row(buffer, debugged?.stopped?))
    }
}

/// The lines of `shown`, rows of `display`, that have a breakpoint of `buffer`'s, or hide one in a
/// fold, in order, into `out`, and those of them whose breakpoints are all lost or among `refused`.
fn breakpoints_in_view(
    buffer: &Buffer,
    display: &DisplaySnapshot,
    (shown, refused): (&[ScreenRow], &[(usize, String)]),
    (out, not_placed): (&mut Vec<usize>, &mut Vec<usize>),
) {
    let (Some(first), Some(last)) = (shown.first(), shown.last()) else {
        return;
    };
    let row_of = |offset| display.buffer_point(offset).row;
    let rows = buffer.breakpoints();
    let from = rows.partition_point(|row| *row < row_of(first.start));
    let to = rows.partition_point(|row| *row <= row_of(last.end));
    let text = buffer.text();
    for row in &rows[from..to.max(from)] {
        let line = display.offset_to_display_point(text.line_start(*row)).row;
        let is_refused = buffer.is_lost_breakpoint(*row)
            || refused.binary_search_by_key(row, |(row, _)| *row).is_ok();
        if out.last() != Some(&line) {
            out.push(line);
            if is_refused {
                not_placed.push(line);
            }
        } else if !is_refused && not_placed.last() == Some(&line) {
            not_placed.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::editor::VisualAids;
    use crate::frame::FrameSize;
    use crate::selection::SelectionSet;
    use crate::window::ViewSize;

    fn numbered(text: &str, rows: usize) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
        editor.set_view_size(ViewSize::new(rows, 20));
        editor.set_visual_aids(VisualAids {
            line_numbers: true,
            ..VisualAids::default()
        });
        editor
    }

    fn rows(editor: &Editor) -> Vec<(String, bool)> {
        let mut gutter = Gutter::default();
        editor.gutter_into(editor.tiled().0.id(), &editor.screen_now(), &mut gutter);
        gutter
            .rows()
            .map(|(text, current)| (text.to_owned(), current))
            .collect()
    }

    #[test]
    fn a_gutter_is_the_digits_at_least_three_and_a_space() {
        assert_eq!(columns_for(1), 4);
        assert_eq!(columns_for(999), 4);
        assert_eq!(columns_for(1000), 5);
        assert_eq!(columns_for(123_456), 7);
    }

    #[test]
    fn numbers_are_right_aligned_and_the_current_line_is_marked() {
        let mut editor = numbered("a\nb\nc", 5);
        editor.current_mut().0.selections = SelectionSet::new(2);
        assert_eq!(
            rows(&editor),
            [
                ("  1 ".to_owned(), false),
                ("  2 ".to_owned(), true),
                ("  3 ".to_owned(), false),
            ],
            "no rows past the buffer's end"
        );
    }

    #[test]
    fn the_text_area_gives_the_gutter_its_columns_and_floats_keep_their_place() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", "a\n"));
        editor.set_frame_size(FrameSize {
            rows: 10,
            columns: 80,
        });
        let area = editor.tiled_regions().area();
        editor.set_visual_aids(VisualAids {
            line_numbers: true,
            ..VisualAids::default()
        });
        let window = editor.tiled_regions();
        assert_eq!((window.gutter.columns, window.text.column), (4, 4));
        assert_eq!(window.text.columns, 76);
        assert_eq!(window.area(), area);
        assert_eq!(editor.window().size().columns, 76);
    }

    #[test]
    fn a_line_count_that_gains_a_digit_widens_the_gutter() {
        let mut editor = numbered(&"x\n".repeat(998), 5);
        assert!(!editor.fit_gutter(), "999 lines");
        let id = editor.window().buffer();
        let edit = crate::buffer::Replacement {
            range: 0..0,
            text: "\n",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        assert!(!editor.fit_gutter(), "the edit laid it out at 1000 lines");
        assert_eq!(editor.tiled_regions().gutter.columns, 5);
        assert_eq!(rows(&editor)[0].0, "   1 ");
    }

    #[test]
    fn a_gutter_that_gains_a_digit_in_a_command_takes_from_its_budget() {
        // One row, so that the rows near the view cost less than a budget.
        let mut editor = numbered(&"x\n".repeat(998), 1);
        let id = editor.window().buffer();
        editor.set_wraps(id, true);
        let columns = editor.window().size().columns;
        editor.begin_undo_group();
        // What the command's edits left: none.
        editor
            .current_mut()
            .0
            .wrap_map_mut()
            .unwrap()
            .spend_budget();
        let edit = crate::buffer::Replacement {
            range: 0..0,
            text: "\n",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        assert_eq!(
            editor.window().size().columns,
            columns - 1,
            "1000 lines, 4 digits"
        );
        let left = editor.window().wrap_map().unwrap().budget_left();
        assert_eq!(
            left, 0,
            "the narrower rows wait for the job, as a command's edits do"
        );
        editor.end_undo_group();
    }

    #[test]
    fn a_gutter_does_not_narrow_while_its_buffer_is_edited() {
        let mut editor = numbered(&"x\n".repeat(999), 5);
        assert_eq!(editor.tiled_regions().gutter.columns, 5, "1000 lines");
        let id = editor.window().buffer();
        let delete = crate::buffer::Replacement {
            range: 0..2,
            text: "",
        };
        editor.apply_edits(id, &[delete]).unwrap();
        editor.fit_gutter();
        assert_eq!(editor.tiled_regions().gutter.columns, 5, "999 lines, still");
        let other = editor.add_buffer(Buffer::from_text("other", "a"));
        editor.show(other);
        editor.show(id);
        assert_eq!(
            editor.tiled_regions().gutter.columns,
            4,
            "shown again, it fits"
        );
    }

    #[test]
    fn another_buffer_shown_takes_its_own_gutter_at_once() {
        let mut editor = numbered(&"x\n".repeat(1000), 5);
        assert_eq!(editor.tiled_regions().gutter.columns, 5);
        let small = editor.add_buffer(Buffer::from_text("small", "a"));
        editor.show(small);
        assert_eq!(editor.tiled_regions().gutter.columns, 4);
        assert_eq!(editor.window().size().columns, 16);
    }

    #[test]
    fn a_frame_narrower_than_the_gutter_is_laid_out_once() {
        let mut editor = numbered("a", 5);
        editor.set_frame_size(FrameSize {
            rows: 5,
            columns: 3,
        });
        assert_eq!(editor.tiled_regions().gutter.columns, 0, "no cut numbers");
        assert!(!editor.fit_gutter());
    }

    #[test]
    fn line_numbers_off_take_no_columns() {
        let editor = Editor::with_buffer(Buffer::from_text("t", "a"));
        assert_eq!(editor.tiled_regions().gutter.columns, 0);
        assert!(rows(&editor).is_empty());
    }

    #[test]
    fn a_picture_has_no_line_numbers() {
        let mut editor = numbered("a\nb", 10);
        let picture = editor.add_buffer(crate::buffer::Buffer::from_text("a.png", "a\nb"));
        editor.show(picture);
        assert!(editor.set_buffer_mode(
            picture,
            crate::buffer::Mode::Image(crate::buffer::ImageFormat::Png)
        ));
        editor.fit_gutter();
        assert_eq!(editor.tiled_regions().gutter.columns, 0);
    }

    #[test]
    fn what_oso_writes_has_no_line_numbers_and_files_keep_theirs() {
        let mut editor = numbered("a\nb", 10);
        let file = editor.window().buffer();
        let help = editor.add_internal_buffer("*Help*", crate::buffer::Mode::Fundamental);
        let directory = editor.add_listing(std::env::temp_dir());
        for written in [help, directory] {
            editor.show(written);
            assert_eq!(editor.tiled_regions().gutter.columns, 0);
            assert!(rows(&editor).is_empty());
            // `goto-line` counts its lines while it reads, so it shows them there too (ADR 0233).
            assert!(editor.numbered_gutter_columns(editor.window()) > 0);
        }
        editor.show(file);
        assert_eq!(editor.tiled_regions().gutter.columns, 4);
        // A file's own lines beside their commits are still a file's.
        let blame = editor.add_internal_buffer("*Blame*", crate::buffer::Mode::GitBlame);
        editor.show(blame);
        assert_eq!(editor.tiled_regions().gutter.columns, 4);
    }

    #[test]
    fn a_terminal_has_no_gutter() {
        let mut editor = numbered("a\nb", 10);
        assert!(editor.tiled_regions().gutter.columns > 0);
        let terminal = editor.add_terminal_buffer("*terminal*");
        editor.show(terminal);
        editor.fit_gutter();
        assert_eq!(editor.tiled_regions().gutter.columns, 0);
        assert!(rows(&editor).is_empty());
    }
}
