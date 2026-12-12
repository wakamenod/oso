//! The parts of libghostty-vt's `snapshot.h`, `formatter.h`, `io.h`, `point.h`, `grid_ref.h`
//! and `selection.h` that oso-term uses to carry a terminal over a restart (ADR 0120, step 11;
//! ADR 0133) and to read the live screen's rows as text while the view is scrolled back (ADR
//! 0121, Q6 as amended), as the release pinned in `ghostty-vt.lock` declares them: the
//! snapshot's encoder and decoder, the formatter's escape sequences for a restart across a
//! library change and its plain text of a selection, the point, grid reference and selection
//! that select a row of the active area or of the whole screen, a grid reference's row, the
//! writer they write through, and `ghostty_free`; and copy mode's read of the whole screen
//! (ADR 0203), which also reads the cursor's cell and the screen's rows.
//! `manifest_tests` checks the enumerators, the structs and the writer against the library's
//! type manifest; the extras bits are `#define`s it leaves out, and the tests of
//! `raw::snapshot` check what they restore and read.
//!
//! Must not depend on: anything in oso; only `raw` calls these.

use std::ffi::{c_int, c_void};

use super::{Allocator, Cell, GResult, Opaque, Row, Terminal};

/// `GhosttySnapshotDecoder`.
pub type SnapshotDecoder = *mut Opaque;
/// `GhosttyFormatter`.
pub type Formatter = *mut Opaque;

/// `GhosttyResult`'s `GHOSTTY_INVALID_VALUE`: for a snapshot, also a program's sequence that
/// was unfinished past what the library kept of it.
pub const INVALID_VALUE: GResult = -2;
/// `GhosttyResult`'s `GHOSTTY_IO_ERROR`: the writer refused what it was given.
pub const IO_ERROR: GResult = -5;

/// `GhosttyTerminalOption`'s `CONTINUATION_MAX_BYTES`: how much of an unfinished sequence the
/// terminal keeps, for a snapshot.
pub const OPT_CONTINUATION_MAX_BYTES: c_int = 32;

// `GhosttySnapshotDecoderOption`.
pub const SNAPSHOT_DECODER_OPT_MAX_CONTINUATION_BYTES: c_int = 1;
pub const SNAPSHOT_DECODER_OPT_RETAIN_CONTINUATION: c_int = 2;
pub const SNAPSHOT_DECODER_OPT_COMPRESS_HISTORY: c_int = 3;
pub const SNAPSHOT_DECODER_OPT_KITTY_IMAGE_STORAGE_LIMIT: c_int = 4;

// `GhosttyFormatterOption`.
pub const FORMATTER_OPT_EMIT: c_int = 1;
pub const FORMATTER_OPT_UNWRAP: c_int = 2;
pub const FORMATTER_OPT_TRIM: c_int = 3;
pub const FORMATTER_OPT_EXTRAS: c_int = 5;
pub const FORMATTER_OPT_SELECTION: c_int = 4;

// `GhosttyFormatterFormat`.
pub const FORMATTER_FORMAT_PLAIN: c_int = 0;
pub const FORMATTER_FORMAT_VT: c_int = 1;

// `GhosttyTerminalData`: the library's own size, which a program's DECCOLM may change; the
// cursor's cell in the active area (`uint16_t` each); and the rows of the screen in use, its
// scrollback's and its active area's (`size_t`).
pub const DATA_COLS: c_int = 1;
pub const DATA_ROWS: c_int = 2;
pub const DATA_CURSOR_X: c_int = 3;
pub const DATA_CURSOR_Y: c_int = 4;
pub const DATA_TOTAL_ROWS: c_int = 14;

// `GhosttyPointTag`.
/// The active area, where the cursor moves: the live screen, wherever the view is.
pub const POINT_TAG_ACTIVE: c_int = 0;
/// The viewport, the rows the view shows, as the render state's rows are: where a row's OSC 8
/// links are read (ADR 0120, "OSC 52 writes and links, as amended").
pub const POINT_TAG_VIEWPORT: c_int = 1;
/// The whole screen in use, its scrollback above its active area: row 0 is the oldest kept.
pub const POINT_TAG_SCREEN: c_int = 2;

// `GhosttyRowData`'s OSC 133 prompt on a row, and `GhosttyRowSemanticPrompt`'s primary prompt's
// row and the rows that go on it; `GhosttyCellData`'s OSC 133 part a cell is in, and `GhosttyCellSemanticContent`'s
// prompt's own cell: copy mode's prompts (ADR 0203).
pub const ROW_DATA_SEMANTIC_PROMPT: c_int = 6;
pub const ROW_SEMANTIC_PROMPT: c_int = 1;
pub const ROW_SEMANTIC_PROMPT_CONTINUATION: c_int = 2;
pub const CELL_DATA_SEMANTIC_CONTENT: c_int = 9;
pub const CELL_SEMANTIC_PROMPT: c_int = 2;

/// `GhosttyPointCoordinate`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PointCoordinate {
    pub x: u16,
    pub y: u32,
}

/// `GhosttyPointValue`: a coordinate, padded to the size the library keeps for its ABI.
#[repr(C)]
#[derive(Clone, Copy)]
pub union PointValue {
    pub coordinate: PointCoordinate,
    pub padding: [u64; 2],
}

/// `GhosttyPoint`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Point {
    pub tag: c_int,
    pub value: PointValue,
}

/// `GhosttyGridRef`: a cell in the library's pages, valid until the terminal changes.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GridRef {
    pub node: *mut c_void,
    pub x: u16,
    pub y: u16,
}

/// `GhosttySelection`: from `start` to `end`, both included.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Selection {
    pub start: GridRef,
    pub end: GridRef,
    pub rectangle: bool,
}

/// `GHOSTTY_FORMATTER_EXTRAS_ALL`: every piece of state the escape sequences can restore.
pub const FORMATTER_EXTRAS_ALL: u32 = 0xFFF;
/// `GHOSTTY_FORMATTER_EXTRAS_NONE`: the cells and their styles, nothing else.
pub const FORMATTER_EXTRAS_NONE: u32 = 0;

/// `GhosttyWriterFn`: takes `len` bytes at `data`; false refuses them, which ends the write.
pub type WriterFn =
    unsafe extern "C" fn(userdata: *mut c_void, data: *const u8, len: usize) -> bool;

/// `GhosttyWriter`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Writer {
    pub write: Option<WriterFn>,
    pub userdata: *mut c_void,
}

unsafe extern "C" {
    pub fn ghostty_snapshot_encode(terminal: Terminal, writer: Writer) -> GResult;
    pub fn ghostty_snapshot_decoder_new_buf(
        allocator: *const Allocator,
        decoder: *mut SnapshotDecoder,
        ptr: *const u8,
        len: usize,
    ) -> GResult;
    pub fn ghostty_snapshot_decoder_set(
        decoder: SnapshotDecoder,
        option: c_int,
        value: *const c_void,
    ) -> GResult;
    pub fn ghostty_snapshot_decoder_decode(
        decoder: SnapshotDecoder,
        terminal: *mut Terminal,
    ) -> GResult;
    pub fn ghostty_snapshot_decoder_free(decoder: SnapshotDecoder);
    pub fn ghostty_formatter_terminal_new(
        allocator: *const Allocator,
        formatter: *mut Formatter,
        terminal: Terminal,
    ) -> GResult;
    pub fn ghostty_formatter_set(
        formatter: Formatter,
        option: c_int,
        value: *const c_void,
    ) -> GResult;
    pub fn ghostty_formatter_format(formatter: Formatter, writer: Writer) -> GResult;
    pub fn ghostty_formatter_free(formatter: Formatter);
    pub fn ghostty_terminal_grid_ref(
        terminal: Terminal,
        point: Point,
        out_ref: *mut GridRef,
    ) -> GResult;
    pub fn ghostty_grid_ref_row(grid_ref: *const GridRef, out_row: *mut Row) -> GResult;
    pub fn ghostty_grid_ref_cell(grid_ref: *const GridRef, out_cell: *mut Cell) -> GResult;
    /// Writes the target of the OSC 8 link of the cell at `grid_ref` into `buf`, `buf_len`
    /// bytes, and how many it wrote, 0 for a cell with none; `OUT_OF_SPACE` with the bytes
    /// needed, and `buf` left alone, if they do not fit.
    pub fn ghostty_grid_ref_hyperlink_uri(
        grid_ref: *const GridRef,
        buf: *mut u8,
        buf_len: usize,
        out_written: *mut usize,
    ) -> GResult;
}
