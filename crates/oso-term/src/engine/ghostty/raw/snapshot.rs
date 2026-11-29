//! libghostty-vt's snapshot and formatter calls, over its C API, for two uses. Carrying a
//! terminal over a restart (ADR 0120, step 11; ADR 0133): the library's snapshot, which the
//! next instance restores exactly (both screens, every mode, a sequence the program had not
//! finished), or, for a restart across a change of the library, whose snapshot format may
//! differ, the escape sequences its formatter writes to redraw the screen in use and its
//! scrollback. And the live screen's rows as plain text wherever the view is scrolled, for a
//! hosted session's state (ADR 0121, Q6 as amended). Each foreign call sits in an `unsafe`
//! block of its own with its `// SAFETY:` comment.
//!
//! Must not depend on: the policy, the thread or the snapshot's types.

use std::ffi::{c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The library's declarations, `snapshot.h`'s and `formatter.h`'s among them.
mod ffi {
    pub use super::super::super::ffi::snapshot::*;
    pub use super::super::super::ffi::*;
}
use super::{Rows, Vt};
use crate::limits;

/// How a terminal is written for the next instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    /// The library's snapshot, for an instance with the same library.
    Snapshot,
    /// Escape sequences that redraw the screen in use and its scrollback.
    Escapes,
}

/// Why a terminal could not be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotEncoded {
    /// It takes more than the bytes it was given.
    TooLarge,
    /// The library refused, with this result.
    Refused(c_int),
}

/// What a write collects, taking each byte from `left`, the bytes left for every terminal
/// written for the same restart.
struct Collected<'a> {
    bytes: Vec<u8>,
    left: &'a AtomicUsize,
    over: bool,
}

/// The writer's callback: appends the bytes, or refuses them once they pass the budget. It
/// never unwinds into the library.
unsafe extern "C" fn collect(userdata: *mut c_void, data: *const u8, len: usize) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `userdata` is the `Collected` that `Vt::encode` lent the writer for this
        // call, alive and reached only through this callback meanwhile.
        let collected = unsafe { &mut *userdata.cast::<Collected<'_>>() };
        let took = collected
            .left
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |left| {
                left.checked_sub(len)
            });
        if took.is_err() {
            collected.over = true;
            return false;
        }
        if len == 0 {
            return true;
        }
        // SAFETY: the library passes `len` readable bytes at `data` for the call.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        collected.bytes.extend_from_slice(bytes);
        true
    }))
    .unwrap_or(false)
}

impl Vt {
    /// Keeps the bytes of a sequence the program has not finished, up to
    /// `limits::CONTINUATION_MAX`, so that a snapshot taken between two reads restores it.
    pub fn track_continuation(&mut self) -> bool {
        let max = limits::CONTINUATION_MAX;
        // SAFETY: the terminal is live; the option takes a pointer to a live `size_t`, which
        // the library copies.
        let set = unsafe {
            ffi::ghostty_terminal_set(
                self.terminal,
                ffi::OPT_CONTINUATION_MAX_BYTES,
                (&raw const max).cast(),
            )
        };
        set == ffi::SUCCESS
    }

    /// The terminal written as `encoding`, its bytes taken from `budget`, which other
    /// terminals of the same restart share; a failed write gives back what it took. A snapshot of a
    /// terminal whose program left a sequence longer than the library kept unfinished ends
    /// that sequence first, with CAN, as a terminal does.
    pub fn encode(
        &mut self,
        encoding: Encoding,
        budget: &AtomicUsize,
    ) -> Result<Vec<u8>, NotEncoded> {
        match self.encode_once(encoding, budget) {
            Err(NotEncoded::Refused(ffi::INVALID_VALUE)) if encoding == Encoding::Snapshot => {
                self.write(b"\x18");
                self.encode_once(encoding, budget)
            }
            other => other,
        }
    }

    fn encode_once(
        &mut self,
        encoding: Encoding,
        budget: &AtomicUsize,
    ) -> Result<Vec<u8>, NotEncoded> {
        self.at = Rows::Unset;
        let mut collected = Collected {
            bytes: Vec::new(),
            left: budget,
            over: false,
        };
        let writer = ffi::Writer {
            write: Some(collect),
            userdata: (&raw mut collected).cast(),
        };
        let done = match encoding {
            // SAFETY: the terminal is live and nothing else touches it during the call; the
            // writer's callback never calls the library, and its userdata is `collected`,
            // which outlives the call.
            Encoding::Snapshot => unsafe { ffi::ghostty_snapshot_encode(self.terminal, writer) },
            Encoding::Escapes => self.format(writer),
        };
        if done != ffi::SUCCESS || collected.over {
            budget.fetch_add(collected.bytes.len(), Ordering::AcqRel);
        }
        if collected.over {
            Err(NotEncoded::TooLarge)
        } else if done == ffi::SUCCESS {
            Ok(collected.bytes)
        } else {
            Err(NotEncoded::Refused(done))
        }
    }

    /// Writes the escape sequences that redraw the terminal through `writer`, with every
    /// extra the formatter has: modes, palette, cursor, scrolling region, tabs, keyboard
    /// modes, character sets.
    fn format(&mut self, writer: ffi::Writer) -> ffi::GResult {
        let mut formatter: ffi::Formatter = ptr::null_mut();
        // SAFETY: a NULL allocator is the library's default; the terminal is live and
        // outlives the formatter, which is freed below.
        let made = unsafe {
            ffi::ghostty_formatter_terminal_new(ptr::null(), &mut formatter, self.terminal)
        };
        if made != ffi::SUCCESS {
            return made;
        }
        let emit = ffi::FORMATTER_FORMAT_VT;
        let extras = ffi::FORMATTER_EXTRAS_ALL;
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
        let done = if set {
            // SAFETY: the formatter is live over a live terminal; the writer is as `encode`
            // says.
            unsafe { ffi::ghostty_formatter_format(formatter, writer) }
        } else {
            ffi::INVALID_VALUE
        };
        // SAFETY: made above and freed once, here.
        unsafe { ffi::ghostty_formatter_free(formatter) };
        done
    }

    /// A terminal of `columns` × `rows` restored from `bytes`, as `encode` wrote them as
    /// `encoding`, with oso's settings and callbacks as `new` installs them; `None` if the
    /// library refuses them. Kitty images stay off, as in a new terminal.
    pub fn restore(
        encoding: Encoding,
        bytes: &[u8],
        size: (u16, u16),
        scrollback_lines: usize,
        xtversion: &'static str,
    ) -> Option<Vt> {
        let (columns, rows) = size;
        match encoding {
            Encoding::Snapshot => {
                // A snapshot larger than this terminal's size and scrollback could hold is
                // refused before it is decoded: a damaged header cannot then drive the Zig
                // decoder into unbounded work (ADR 0120, step 11; ADR 0133's size cap).
                if bytes.len() > snapshot_cap(columns, rows, scrollback_lines) {
                    return None;
                }
                Vt::make(columns, rows, scrollback_lines, xtversion, |terminal| {
                    decode(bytes, terminal)
                })
            }
            Encoding::Escapes => {
                let mut vt = Vt::new(columns, rows, scrollback_lines, xtversion)?;
                vt.write(bytes);
                Some(vt)
            }
        }
    }
}

/// The most bytes a snapshot of a `columns` x `rows` terminal keeping `scrollback` lines may
/// take: every cell of the active screen and the scrollback at a generous ceiling per cell
/// (cell, style, link and grapheme share), the longest unfinished sequence, and a fixed
/// overhead. A legitimate snapshot stays well under it; a damaged one claiming far more is
/// refused.
fn snapshot_cap(columns: u16, rows: u16, scrollback: usize) -> usize {
    /// A ceiling on a cell's encoded bytes, well above what any cell takes.
    const PER_CELL: usize = 64;
    /// Fixed overhead: the envelope, the records' headers, modes, palette and the like.
    const OVERHEAD: usize = 1 << 16;
    let lines = (rows as usize).saturating_add(scrollback.min(limits::SCROLLBACK_MAX));
    let cells = lines.saturating_mul(columns as usize);
    cells
        .saturating_mul(PER_CELL)
        .saturating_add(limits::CONTINUATION_MAX)
        .saturating_add(OVERHEAD)
}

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
        // The value's bytes past the coordinate are zero, not left unset.
        let mut value = ffi::PointValue { padding: [0; 2] };
        value.coordinate = ffi::PointCoordinate { x, y: u32::from(y) };
        let point = ffi::Point {
            tag: ffi::POINT_TAG_ACTIVE,
            value,
        };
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

/// Decodes the snapshot `bytes` into `terminal`, a terminal the caller then owns.
fn decode(bytes: &[u8], terminal: &mut ffi::Terminal) -> ffi::GResult {
    let mut decoder: ffi::SnapshotDecoder = ptr::null_mut();
    // SAFETY: a NULL allocator is the library's default. The decoder borrows `bytes`, which
    // stay readable and unchanged until it is freed below.
    let made = unsafe {
        ffi::ghostty_snapshot_decoder_new_buf(
            ptr::null(),
            &mut decoder,
            bytes.as_ptr(),
            bytes.len(),
        )
    };
    if made != ffi::SUCCESS {
        return made;
    }
    let continuation = limits::CONTINUATION_MAX;
    let off = false;
    let no_images = 0u64;
    let settings: [(c_int, *const c_void); 4] = [
        (
            ffi::SNAPSHOT_DECODER_OPT_MAX_CONTINUATION_BYTES,
            (&raw const continuation).cast(),
        ),
        (
            ffi::SNAPSHOT_DECODER_OPT_RETAIN_CONTINUATION,
            (&raw const off).cast(),
        ),
        (
            ffi::SNAPSHOT_DECODER_OPT_COMPRESS_HISTORY,
            (&raw const off).cast(),
        ),
        (
            ffi::SNAPSHOT_DECODER_OPT_KITTY_IMAGE_STORAGE_LIMIT,
            (&raw const no_images).cast(),
        ),
    ];
    let set = settings.into_iter().all(|(option, value)| {
        // SAFETY: the decoder is live and has not started; each value points to a live local
        // of the option's type in snapshot.h (`size_t`, `bool`, `bool`, `uint64_t`), which
        // the library copies.
        unsafe { ffi::ghostty_snapshot_decoder_set(decoder, option, value) == ffi::SUCCESS }
    });
    let done = if set {
        // SAFETY: the decoder is live and has not started; `terminal` is written on success,
        // and set to NULL on every error.
        unsafe { ffi::ghostty_snapshot_decoder_decode(decoder, terminal) }
    } else {
        ffi::INVALID_VALUE
    };
    // SAFETY: made above and freed once, here; a decoded terminal stays the caller's.
    unsafe { ffi::ghostty_snapshot_decoder_free(decoder) };
    done
}

#[cfg(test)]
mod tests {
    use super::{Encoding, Vt, snapshot_cap};
    use crate::engine::ghostty::tests::XTVERSION;
    use crate::limits;

    #[test]
    fn the_cap_covers_a_real_snapshot_and_refuses_an_oversized_one() {
        // A real snapshot of a small terminal restores; a blob larger than the cap does not,
        // so a damaged header cannot drive the decoder into unbounded work.
        let mut vt = Vt::new(80, 24, 100, XTVERSION).expect("a terminal");
        vt.write(b"\x1b[1;32mhello\x1b[0m\r\nworld");
        let budget = std::sync::atomic::AtomicUsize::new(usize::MAX / 2);
        let bytes = vt.encode(Encoding::Snapshot, &budget).expect("a snapshot");
        let cap = snapshot_cap(80, 24, 100);
        assert!(
            bytes.len() <= cap,
            "a real snapshot fits: {} <= {cap}",
            bytes.len()
        );
        assert!(Vt::restore(Encoding::Snapshot, &bytes, (80, 24), 100, XTVERSION).is_some());

        let huge = vec![0u8; cap + 1];
        assert!(Vt::restore(Encoding::Snapshot, &huge, (80, 24), 100, XTVERSION).is_none());
    }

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

    #[test]
    fn the_cap_scales_with_size_and_scrollback_and_never_overflows() {
        assert!(snapshot_cap(1, 1, 0) >= limits::CONTINUATION_MAX);
        assert!(snapshot_cap(1000, 500, limits::SCROLLBACK_MAX) > snapshot_cap(80, 24, 100));
        // A size and scrollback at their ceilings do not overflow the cap.
        let _ = snapshot_cap(u16::MAX, u16::MAX, usize::MAX);
    }
}
