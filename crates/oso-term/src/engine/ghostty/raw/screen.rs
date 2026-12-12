//! libghostty-vt's formatter as plain text, over its C API: the live screen's rows wherever
//! the view is scrolled, for a hosted session's state (ADR 0121, Q6 as amended), and the whole
//! screen's rows, its scrollback's with them, for copy mode (ADR 0203), with each row's soft
//! wrap and the cursor's cell; and a viewport cell's OSC 8 target (ADR 0120, "OSC 52 writes and
//! links, as amended"). Each foreign call sits in an `unsafe` block of its own with its
//! `// SAFETY:` comment.
//!
//! Must not depend on: the policy, the thread or the snapshot's types.

use std::ffi::{c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

/// The library's declarations, `formatter.h`'s, `point.h`'s and `grid_ref.h`'s among them.
mod ffi {
    pub use super::super::super::ffi::snapshot::*;
    pub use super::super::super::ffi::*;
}
use super::Vt;
use crate::limits;

/// What the formatter wrote of a row or a block of rows: at most `max` bytes, and whether more
/// were refused.
struct Text {
    bytes: Vec<u8>,
    max: usize,
    over: bool,
}

/// Rows formatted at once. Each format walks the library's pages to its selection, which a
/// full scrollback makes cost (about 4 µs at 100,000 lines), so a read takes a few formats,
/// not one a row.
const BLOCK_ROWS: u16 = 40;

/// The most text a block keeps: past it, its rows are read one at a time, each cut at its
/// bound, so that rows of long clusters cost no more than their bound.
const BLOCK_BYTES: usize = BLOCK_ROWS as usize * limits::LIVE_ROW_BYTES_MAX * 2;

/// The writer's callback for a row or a block: appends the bytes up to its bound and refuses
/// the rest, which ends the write. It never unwinds into the library.
unsafe extern "C" fn collect_text(userdata: *mut c_void, data: *const u8, len: usize) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `userdata` is the `Text` that `Vt::format_text` lent the writer for this
        // call, alive and reached only through this callback meanwhile.
        let text = unsafe { &mut *userdata.cast::<Text>() };
        if len == 0 {
            return true;
        }
        // SAFETY: the library passes `len` readable bytes at `data` for the call.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        let room = text.max.saturating_sub(text.bytes.len());
        if bytes.len() > room {
            text.bytes.extend_from_slice(&bytes[..room]);
            text.over = true;
            return false;
        }
        text.bytes.extend_from_slice(bytes);
        true
    }))
    .unwrap_or(false)
}

impl Vt {
    /// The active area's last `most` non-empty rows, at the library's own size, into
    /// `out`, emptied first, top first: the live screen as the program drew it, wherever the
    /// view is scrolled. Each is its plain text, trailing spaces cut, at most
    /// `limits::LIVE_ROW_BYTES_MAX` bytes cut on a character's boundary. One formatter reads
    /// blocks of [`BLOCK_ROWS`] rows from the bottom, and a block of more than [`BLOCK_BYTES`]
    /// a row at a time, until `most` rows are kept: at most 13 formats for 500 rows, and one a
    /// row only for such a block. False if the library refused one: `out` then holds nothing.
    pub fn live_rows(&mut self, most: usize, out: &mut Vec<String>) -> bool {
        out.clear();
        let (columns, rows) = self.size();
        if most == 0 || columns == 0 || rows == 0 {
            return true;
        }
        let mut formatter: ffi::Formatter = ptr::null_mut();
        // SAFETY: a NULL allocator is the library's default; the terminal is live and
        // outlives the formatter, which is freed below.
        let made = unsafe {
            ffi::ghostty_formatter_terminal_new(ptr::null(), &mut formatter, self.terminal)
        };
        if made != ffi::SUCCESS {
            return false;
        }
        let read = self.format_rows(formatter, (columns, rows), most, out);
        // SAFETY: made above and freed once, here.
        unsafe { ffi::ghostty_formatter_free(formatter) };
        if !read {
            out.clear();
        }
        out.reverse();
        read
    }

    /// `live_rows`' reads with `formatter`, bottom first.
    fn format_rows(
        &self,
        formatter: ffi::Formatter,
        (columns, rows): (u16, u16),
        most: usize,
        out: &mut Vec<String>,
    ) -> bool {
        let emit = ffi::FORMATTER_FORMAT_PLAIN;
        let (on, off) = (true, false);
        let settings: [(c_int, *const c_void); 3] = [
            (ffi::FORMATTER_OPT_EMIT, (&raw const emit).cast()),
            (ffi::FORMATTER_OPT_TRIM, (&raw const on).cast()),
            (ffi::FORMATTER_OPT_UNWRAP, (&raw const off).cast()),
        ];
        let set = settings.into_iter().all(|(option, value)| {
            // SAFETY: the formatter is live; each value points to a live local of the
            // option's type in formatter.h (`GhosttyFormatterFormat`, `bool`), which the
            // library copies.
            unsafe { ffi::ghostty_formatter_set(formatter, option, value) == ffi::SUCCESS }
        });
        if !set {
            return false;
        }
        let mut text = Text {
            bytes: Vec::with_capacity(BLOCK_BYTES),
            max: BLOCK_BYTES,
            over: false,
        };
        let mut block: Vec<String> = Vec::new();
        out.reserve(most);
        let mut bottom = rows;
        while bottom > 0 && out.len() < most {
            let top = bottom.saturating_sub(BLOCK_ROWS);
            block.clear();
            let last = columns - 1;
            match self.format_text(
                formatter,
                (0, top),
                (last, bottom - 1),
                BLOCK_BYTES,
                &mut text,
            ) {
                Some(true) => block.extend(block_rows(&text.bytes)),
                // Long rows: each is read to its bound only.
                Some(false) => {
                    for y in top..bottom {
                        let max = limits::LIVE_ROW_BYTES_MAX;
                        if self
                            .format_text(formatter, (0, y), (last, y), max, &mut text)
                            .is_none()
                        {
                            return false;
                        }
                        let row = row_text(&text);
                        if !row.is_empty() {
                            block.push(row);
                        }
                    }
                }
                None => return false,
            }
            for row in block.drain(..).rev() {
                if out.len() >= most {
                    break;
                }
                out.push(row);
            }
            bottom = top;
        }
        true
    }

    /// The plain text of the active area's cells from `start` to `end`, both `(x, y)` and
    /// included, into `text`, emptied first, at most `max` bytes: `Some(true)` if it all fit,
    /// `Some(false)` if it was cut there, `None` if the library refused.
    fn format_text(
        &self,
        formatter: ffi::Formatter,
        start: (u16, u16),
        end: (u16, u16),
        max: usize,
        text: &mut Text,
    ) -> Option<bool> {
        let (Some(start), Some(end)) = (
            self.active_ref(start.0, start.1),
            self.active_ref(end.0, end.1),
        ) else {
            return None;
        };
        self.format_selected(formatter, start, end, max, text)
    }

    /// The text of the cells from `start` to `end`, both included, as `format_text` gives it.
    fn format_selected(
        &self,
        formatter: ffi::Formatter,
        start: ffi::GridRef,
        end: ffi::GridRef,
        max: usize,
        text: &mut Text,
    ) -> Option<bool> {
        let selection = ffi::Selection {
            start,
            end,
            rectangle: false,
        };
        // SAFETY: the formatter is live; the value points to a live `GhosttySelection` whose
        // references were made just now from the live terminal, unchanged since, and the
        // library copies it.
        let selected = unsafe {
            ffi::ghostty_formatter_set(
                formatter,
                ffi::FORMATTER_OPT_SELECTION,
                (&raw const selection).cast(),
            )
        };
        if selected != ffi::SUCCESS {
            return None;
        }
        text.bytes.clear();
        text.max = max;
        text.over = false;
        let writer = ffi::Writer {
            write: Some(collect_text),
            userdata: (&raw mut *text).cast(),
        };
        // SAFETY: the formatter is live over a live terminal that nothing else touches during
        // the call; the writer's callback never calls the library, and its userdata is
        // `text`, which outlives the call.
        let done = unsafe { ffi::ghostty_formatter_format(formatter, writer) };
        match done {
            ffi::SUCCESS => Some(true),
            ffi::IO_ERROR if text.over => Some(false),
            _ => None,
        }
    }

    /// The terminal's columns and rows as the library has them: a program's DECCOLM changes
    /// them without a resize from oso.
    fn size(&self) -> (u16, u16) {
        let (mut columns, mut rows) = (0u16, 0u16);
        for (data, out) in [
            (ffi::DATA_COLS, &raw mut columns),
            (ffi::DATA_ROWS, &raw mut rows),
        ] {
            // SAFETY: the terminal is live, and `out` points to a live `uint16_t`, the data's
            // output type in terminal.h.
            unsafe { ffi::ghostty_terminal_get(self.terminal, data, out.cast()) };
        }
        (columns, rows)
    }

    /// The grid reference of cell (`x`, `y`) of the active area, if the library has one.
    fn active_ref(&self, x: u16, y: u16) -> Option<ffi::GridRef> {
        self.grid_ref(ffi::POINT_TAG_ACTIVE, x, u32::from(y))
    }

    /// The grid reference of cell (`x`, `y`) of the whole screen, its scrollback's rows first.
    fn screen_ref(&self, x: u16, y: u32) -> Option<ffi::GridRef> {
        self.grid_ref(ffi::POINT_TAG_SCREEN, x, y)
    }

    /// The grid reference of cell (`x`, `y`) in the area `tag` names, if the library has one.
    fn grid_ref(&self, tag: c_int, x: u16, y: u32) -> Option<ffi::GridRef> {
        // The value's bytes past the coordinate are zero, not left unset.
        let mut value = ffi::PointValue { padding: [0; 2] };
        value.coordinate = ffi::PointCoordinate { x, y };
        let point = ffi::Point { tag, value };
        let mut found = ffi::GridRef {
            node: ptr::null_mut(),
            x: 0,
            y: 0,
        };
        // SAFETY: the terminal is live; `found` is a live `GhosttyGridRef` the library writes
        // on success.
        let got = unsafe { ffi::ghostty_terminal_grid_ref(self.terminal, point, &mut found) };
        (got == ffi::SUCCESS && !found.node.is_null()).then_some(found)
    }
}

/// Copy mode's reader of the whole screen in use (ADR 0203): one formatter, made once and
/// freed with the reader, that writes the VT text, styles as SGR sequences and nothing else of
/// the terminal's state, with each row its own line and its spaces not trimmed, so that a
/// soft-wrapped row keeps a space it ends with. Blank cells at a row's end are not written. Its reads borrow the
/// terminal, so nothing changes it meanwhile.
pub struct ScreenReader<'a> {
    vt: &'a Vt,
    formatter: ffi::Formatter,
    text: Text,
}

impl Vt {
    /// A reader of the screen's rows, `None` if the library refuses its formatter.
    pub fn screen_reader(&self) -> Option<ScreenReader<'_>> {
        let mut formatter: ffi::Formatter = ptr::null_mut();
        // SAFETY: a NULL allocator is the library's default; the terminal is live and
        // outlives the formatter, which the reader frees.
        let made = unsafe {
            ffi::ghostty_formatter_terminal_new(ptr::null(), &mut formatter, self.terminal)
        };
        if made != ffi::SUCCESS {
            return None;
        }
        let reader = ScreenReader {
            vt: self,
            formatter,
            text: Text {
                bytes: Vec::new(),
                max: 0,
                over: false,
            },
        };
        // The VT text, its styles as SGR sequences, which copy mode reads its colors from,
        // with none of the terminal's other state.
        let emit = ffi::FORMATTER_FORMAT_VT;
        let extras = ffi::FORMATTER_EXTRAS_NONE;
        let off = false;
        let settings: [(c_int, *const c_void); 4] = [
            (ffi::FORMATTER_OPT_EMIT, (&raw const emit).cast()),
            (ffi::FORMATTER_OPT_EXTRAS, (&raw const extras).cast()),
            (ffi::FORMATTER_OPT_TRIM, (&raw const off).cast()),
            (ffi::FORMATTER_OPT_UNWRAP, (&raw const off).cast()),
        ];
        let set = settings.into_iter().all(|(option, value)| {
            // SAFETY: the formatter is live; each value points to a live local of the
            // option's type in formatter.h (`GhosttyFormatterFormat`, `uint32_t`, `bool`),
            // which the library copies.
            unsafe { ffi::ghostty_formatter_set(formatter, option, value) == ffi::SUCCESS }
        });
        set.then_some(reader)
    }

    /// The active area's columns and rows as the library has them, which a program's DECCOLM
    /// may have changed.
    pub fn library_size(&self) -> (u16, u16) {
        self.size()
    }

    /// The rows of the screen in use: its scrollback's, then its active area's.
    pub fn total_rows(&self) -> usize {
        let mut total = 0usize;
        // SAFETY: the terminal is live, and `total` is a live `size_t`, the data's output
        // type in terminal.h.
        unsafe {
            ffi::ghostty_terminal_get(self.terminal, ffi::DATA_TOTAL_ROWS, (&raw mut total).cast())
        };
        total
    }

    /// The cursor's cell in the active area, as (column, row).
    pub fn cursor_cell(&self) -> (u16, u16) {
        let (mut x, mut y) = (0u16, 0u16);
        for (data, out) in [
            (ffi::DATA_CURSOR_X, &raw mut x),
            (ffi::DATA_CURSOR_Y, &raw mut y),
        ] {
            // SAFETY: the terminal is live, and `out` points to a live `uint16_t`, the data's
            // output type in terminal.h.
            unsafe { ffi::ghostty_terminal_get(self.terminal, data, out.cast()) };
        }
        (x, y)
    }
}

impl ScreenReader<'_> {
    /// The VT text of the whole screen's rows `top` to `bottom`, both included, each row a
    /// line with its spaces kept, at most `max` bytes: the text and whether it all fit, or
    /// `None` if the library refused. Blank rows at its end leave no line.
    pub fn rows(&mut self, top: u32, bottom: u32, max: usize) -> Option<(&[u8], bool)> {
        let (columns, _) = self.vt.size();
        let last = columns.checked_sub(1)?;
        let (Some(start), Some(end)) =
            (self.vt.screen_ref(0, top), self.vt.screen_ref(last, bottom))
        else {
            return None;
        };
        let fit = self
            .vt
            .format_selected(self.formatter, start, end, max, &mut self.text)?;
        Some((&self.text.bytes, fit))
    }

    /// The VT text of row `y`'s first `cells` cells, as `rows` gives it: what stands before a
    /// cursor in column `cells`.
    pub fn cells(&mut self, y: u32, cells: u16, max: usize) -> Option<(&[u8], bool)> {
        let Some(last) = cells.checked_sub(1) else {
            self.text.bytes.clear();
            return Some((&self.text.bytes, true));
        };
        let (Some(start), Some(end)) = (self.vt.screen_ref(0, y), self.vt.screen_ref(last, y))
        else {
            return None;
        };
        let fit = self
            .vt
            .format_selected(self.formatter, start, end, max, &mut self.text)?;
        Some((&self.text.bytes, fit))
    }

    /// What the whole screen's row `y` is marked with: whether it goes on in the next one, a
    /// soft wrap, whether a prompt starts on it (OSC 133's `A` or `P`), and whether it goes on a
    /// prompt of several lines. `None` if the library has
    /// no such row.
    pub fn row_marks(&self, y: u32) -> Option<RowMarks> {
        let at = self.vt.screen_ref(0, y)?;
        let mut row: ffi::Row = 0;
        // SAFETY: `at` was made just now from the live terminal, unchanged since, and `row` is
        // a live `GhosttyRow` the library writes on success.
        let got = unsafe { ffi::ghostty_grid_ref_row(&raw const at, &raw mut row) };
        if got != ffi::SUCCESS {
            return None;
        }
        let mut wrapped = false;
        // SAFETY: `row` is the library's value from the call above, for a terminal unchanged
        // since, and `wrapped` is a live `bool`, the data's output type in screen.h.
        let got =
            unsafe { ffi::ghostty_row_get(row, ffi::ROW_DATA_WRAP, (&raw mut wrapped).cast()) };
        if got != ffi::SUCCESS {
            return None;
        }
        let mut prompt: c_int = 0;
        // SAFETY: as above; `prompt` is a live `GhosttyRowSemanticPrompt`, an `int` enum.
        let got = unsafe {
            ffi::ghostty_row_get(row, ffi::ROW_DATA_SEMANTIC_PROMPT, (&raw mut prompt).cast())
        };
        let read = got == ffi::SUCCESS;
        Some(RowMarks {
            wrapped,
            prompt: read && prompt == ffi::ROW_SEMANTIC_PROMPT,
            continuation: read && prompt == ffi::ROW_SEMANTIC_PROMPT_CONTINUATION,
        })
    }

    /// How many cells at the start of the whole screen's row `y` are a prompt's own (OSC 133),
    /// at most `most`: the column its input starts at. A prompt's cells come first on its row,
    /// so it is found in a binary search, a few reads of a cell.
    pub fn prompt_cells(&self, y: u32, most: u16) -> u16 {
        let (mut low, mut high) = (0u16, most);
        while low < high {
            let middle = low + (high - low) / 2;
            if self.is_prompt_cell(middle, y) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    /// Cell (`x`, `y`) of the whole screen, packed, `None` if the library has no such cell.
    pub fn cell(&self, x: u16, y: u32) -> Option<ffi::Cell> {
        let at = self.vt.screen_ref(x, y)?;
        let mut cell: ffi::Cell = 0;
        // SAFETY: `at` was made just now from the live terminal, unchanged since, and `cell` is
        // a live `GhosttyCell` the library writes on success.
        let got = unsafe { ffi::ghostty_grid_ref_cell(&raw const at, &raw mut cell) };
        (got == ffi::SUCCESS).then_some(cell)
    }

    /// Whether cell (`x`, `y`) of the whole screen is a prompt's own.
    fn is_prompt_cell(&self, x: u16, y: u32) -> bool {
        let Some(cell) = self.cell(x, y) else {
            return false;
        };
        let mut semantic: c_int = 0;
        // SAFETY: `cell` is the library's value from the call above, and `semantic` is a live
        // `GhosttyCellSemanticContent`, an `int` enum.
        let got = unsafe {
            ffi::ghostty_cell_get(
                cell,
                ffi::CELL_DATA_SEMANTIC_CONTENT,
                (&raw mut semantic).cast(),
            )
        };
        got == ffi::SUCCESS && semantic == ffi::CELL_SEMANTIC_PROMPT
    }
}

/// What a row of the whole screen is marked with, for copy mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowMarks {
    pub wrapped: bool,
    pub prompt: bool,
    pub continuation: bool,
}

impl Drop for ScreenReader<'_> {
    fn drop(&mut self) {
        // SAFETY: made in `screen_reader` and freed once, here.
        unsafe { ffi::ghostty_formatter_free(self.formatter) };
    }
}

/// A row's text as `Vt::live_rows` keeps it: a row cut short ends on its last whole character,
/// and no row ends in spaces or line ends.
fn row_text(row: &Text) -> String {
    let bytes = if row.over {
        let whole = std::str::from_utf8(&row.bytes).map_or_else(|e| e.valid_up_to(), str::len);
        &row.bytes[..whole]
    } else {
        &row.bytes[..]
    };
    let text = String::from_utf8_lossy(bytes);
    text.trim_end_matches([' ', '\n', '\r']).to_owned()
}

/// The non-empty rows of a block's whole text, top first, one a line, each as `row_text` keeps a
/// row: cut at `limits::LIVE_ROW_BYTES_MAX` on a character's boundary.
fn block_rows(bytes: &[u8]) -> impl Iterator<Item = String> + '_ {
    bytes
        .split(|&byte| byte == b'\n')
        .map(|line| {
            let line = String::from_utf8_lossy(line);
            let line = line.trim_end_matches([' ', '\r']);
            let mut end = line.len().min(limits::LIVE_ROW_BYTES_MAX);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            line[..end].to_owned()
        })
        .filter(|line| !line.is_empty())
}

impl Vt {
    /// The target of the link of the viewport's cell (`x`, `y`) into `buf`: its length, or
    /// `None` if the cell has no link, its target is longer than `buf`, or the library refused.
    /// The render state's rows are the viewport's, so `y` is a row's index in a snapshot. The
    /// terminal must not have changed since the render state was updated.
    pub fn link(&self, x: u16, y: u16, buf: &mut [u8]) -> Option<usize> {
        let at = self.grid_ref(ffi::POINT_TAG_VIEWPORT, x, u32::from(y))?;
        let mut written = 0usize;
        // SAFETY: `at` was made just now from the live terminal, unchanged since; `buf` is
        // `buf.len()` writable bytes the library writes at most that many of, and `written` is
        // a live `size_t`.
        let got = unsafe {
            ffi::ghostty_grid_ref_hyperlink_uri(
                &raw const at,
                buf.as_mut_ptr(),
                buf.len(),
                &raw mut written,
            )
        };
        (got == ffi::SUCCESS && written > 0 && written <= buf.len()).then_some(written)
    }
}

#[cfg(test)]
mod tests {
    use super::Vt;
    use crate::engine::ghostty::tests::XTVERSION;
    use crate::limits;

    #[test]
    fn live_rows_are_the_active_areas_last_non_empty_rows_wherever_the_view_is() {
        let mut vt = Vt::new(10, 6, 100, XTVERSION).expect("a terminal");
        for n in 0..20 {
            vt.write(format!("old {n}\r\n").as_bytes());
        }
        vt.write(b"a  \r\n\r\n\xe6\x97\xa5\xe6\x9c\xac e\xcc\x81\r\n> ");
        vt.scroll(Some(-10));
        let mut out = vec!["stale".to_owned()];
        assert!(vt.live_rows(3, &mut out));
        // The blank row is skipped, trailing spaces cut, wide and combined text kept whole.
        assert_eq!(out, ["a", "日本 e\u{301}", ">"]);
        assert!(vt.live_rows(0, &mut out));
        assert!(out.is_empty());
        assert!(vt.live_rows(40, &mut out));
        assert_eq!(
            out,
            ["old 18", "old 19", "a", "日本 e\u{301}", ">"],
            "the screen's rows only"
        );
    }

    /// A program that switches the columns itself (DECCOLM, with mode 40 allowing it) cannot
    /// make the read take cells the library does not have: it reads the library's own size.

    #[test]
    fn a_program_that_changes_the_columns_is_read_at_the_librarys_size() {
        let mut vt = Vt::new(80, 4, 100, XTVERSION).expect("a terminal");
        vt.write(b"\x1b[?40h\x1b[?3h");
        vt.write(format!("{}\r\n> ", "w".repeat(132)).as_bytes());
        let mut out = Vec::new();
        assert!(vt.live_rows(4, &mut out));
        assert_eq!(out, ["w".repeat(132), ">".to_owned()]);
        vt.write(b"\x1b[?3l> narrow");
        assert!(vt.live_rows(4, &mut out));
        assert_eq!(out, ["> narrow"]);
    }

    /// The read goes up a block of rows at a time: rows past a block's top keep their order,
    /// and blank blocks give nothing.

    #[test]
    fn rows_are_read_in_order_across_blocks() {
        let mut vt = Vt::new(10, 100, 0, XTVERSION).expect("a terminal");
        let top: String = (0..30).map(|n| format!("row {n}\r\n")).collect();
        vt.write(format!("{top}\x1b[100;1H> ").as_bytes());
        let mut out = Vec::new();
        assert!(vt.live_rows(40, &mut out));
        let mut want: Vec<String> = (0..30).map(|n| format!("row {n}")).collect();
        want.push(">".to_owned());
        assert_eq!(out, want);
        assert!(vt.live_rows(5, &mut out));
        assert_eq!(out, want[26..]);
    }

    /// A block whose text passes its bound is read a row at a time, each row cut at its own.

    #[test]
    fn a_block_of_long_rows_is_read_a_row_at_a_time() {
        let columns = 1000u16;
        let mut vt = Vt::new(columns, 40, 0, XTVERSION).expect("a terminal");
        let row = "€".repeat(usize::from(columns));
        let rows: Vec<String> = (0..40).map(|_| row.clone()).collect();
        assert!(rows.len() * row.len() > super::BLOCK_BYTES);
        vt.write(rows.join("").as_bytes());
        let mut out = Vec::new();
        assert!(vt.live_rows(40, &mut out));
        assert_eq!(out.len(), 40);
        assert!(
            out.iter().all(|row| *row == "€".repeat(341)),
            "{:?}",
            out[0].len()
        );
    }

    #[test]
    fn a_long_row_is_cut_on_a_characters_boundary() {
        let columns = 1000u16;
        let mut vt = Vt::new(columns, 2, 0, XTVERSION).expect("a terminal");
        // 2 + 341 × 3 bytes on one row of 343 columns: the bound falls inside the last `€`.
        let line = format!("aa{}", "€".repeat(341));
        assert!(line.len() > limits::LIVE_ROW_BYTES_MAX);
        vt.write(line.as_bytes());
        let mut out = Vec::new();
        assert!(vt.live_rows(2, &mut out));
        assert_eq!(out, [format!("aa{}", "€".repeat(340))]);
    }

    /// OSC 133's marks reach the library's rows and cells: a prompt's row says so, and its
    /// own cells end where its input starts.
    #[test]
    fn a_prompt_row_and_its_cells_are_read() {
        let mut vt = Vt::new(20, 4, 100, XTVERSION).expect("a terminal");
        vt.write(b"out\r\n\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07a\r\n");
        let reader = vt.screen_reader().expect("a reader");
        let marks: Vec<bool> = (0..3)
            .map(|y| reader.row_marks(y).expect("a row").prompt)
            .collect();
        assert_eq!(marks, [false, true, false]);
        assert_eq!(reader.prompt_cells(1, 20), 2, "`$ ` is the prompt's");
        assert_eq!(reader.prompt_cells(0, 20), 0);
    }

    /// A prompt redrawn by its line editor is marked with `P`, which starts a prompt with no
    /// fresh line, as the shell integration scripts' prompts are (ADR 0203, step 2b).
    #[test]
    fn a_prompt_marked_with_p_is_a_prompt_too() {
        let mut vt = Vt::new(20, 4, 100, XTVERSION).expect("a terminal");
        vt.write(b"out\r\n\x1b]133;P;k=i\x07$ \x1b]133;B\x07ls\r\n");
        let reader = vt.screen_reader().expect("a reader");
        assert!(reader.row_marks(1).expect("a row").prompt);
        assert_eq!(reader.prompt_cells(1, 20), 2);
    }

    /// The rows after a prompt's first, up to its input, are marked as its continuation.
    #[test]
    fn a_prompt_of_several_lines_marks_its_rows_after_the_first() {
        let mut vt = Vt::new(20, 6, 100, XTVERSION).expect("a terminal");
        vt.write(b"out\r\n\x1b]133;A\x07\x1b]133;P;k=i\x07\r\ninfo\r\n> \x1b]133;B\x07ls");
        let reader = vt.screen_reader().expect("a reader");
        let marks: Vec<(bool, bool)> = (0..4)
            .map(|y| reader.row_marks(y).map(|m| (m.prompt, m.continuation)))
            .collect::<Option<_>>()
            .expect("rows");
        assert_eq!(
            marks,
            [(false, false), (true, false), (false, true), (false, true)]
        );
        assert_eq!(reader.prompt_cells(3, 20), 2, "`> ` before the input");
    }

    #[test]
    fn a_cells_target_is_read_and_one_too_long_or_absent_is_none() {
        let mut vt = Vt::new(20, 3, 100, XTVERSION).expect("a terminal");
        vt.write(b"\x1b]8;;https://example.com/a\x1b\\link\x1b]8;;\x1b\\ plain");
        vt.update();
        let mut buf = [0u8; 64];
        let len = vt.link(0, 0, &mut buf).expect("a link");
        assert_eq!(&buf[..len], b"https://example.com/a");
        assert_eq!(vt.link(5, 0, &mut buf), None, "plain text");
        assert_eq!(vt.link(0, 0, &mut [0u8; 8]), None, "longer than the buffer");
        assert_eq!(vt.link(0, 2, &mut buf), None, "an empty row");
    }
}
