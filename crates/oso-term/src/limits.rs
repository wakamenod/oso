//! The bounds every terminal keeps, whatever a program prints (ADR 0120): scrollback, queues,
//! the sizes of what a sequence may carry and what a key encodes to, how long a synchronized
//! update or output still coming may hold the view, the grid's size, the live rows a snapshot carries and the text
//! copy mode reads.
//!
//! Must not depend on: anything else in the crate.

use oso_platform::process::pty::Size;

/// Scrollback lines when `[terminal] scrollback` says nothing.
pub const SCROLLBACK_DEFAULT: usize = 10_000;
/// The most scrollback lines a terminal keeps.
pub const SCROLLBACK_MAX: usize = 100_000;
/// The most memory a terminal's scrollback holds (ADR 0120, step 1's condition 4): lines of
/// many cells, or of cells that each hold a long cluster, are dropped sooner than the line
/// count says.
pub(crate) const SCROLLBACK_BYTES_MAX: usize = 256 << 20;
/// The most input bytes queued for a program; `Terminal::send` refuses more.
pub const INPUT_QUEUE_MAX: usize = 16 << 20;

/// The most bytes one key or one mouse report encodes to. `Terminal::send_key` and
/// `Terminal::send_pointer` hold this much of the input queue for each until its thread has
/// encoded it, and give back what it did not take.
pub(crate) const KEY_BYTES_MAX: usize = 128;
/// The longest a synchronized update (mode 2026) holds snapshots back: Ghostty's own app's
/// limit. Past it a terminal sends snapshots as if no hold were open, until the program ends
/// that hold.
pub(crate) const RENDER_HOLD_MAX: std::time::Duration = std::time::Duration::from_secs(1);
/// How long snapshots wait; tests give a terminal waits of their own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Waits {
    /// At most this long while a synchronized update is open.
    pub hold: std::time::Duration,
    /// After output, until none came for this long.
    pub quiet: std::time::Duration,
    /// But at most this long after the first output no snapshot shows yet.
    pub most: std::time::Duration,
    /// The first output this soon after input does not wait for quiet.
    pub after_input: std::time::Duration,
}
/// Every terminal's waits (ADR 0120, Q4 as amended). The PTY's `poll` counts whole
/// milliseconds, so a shorter quiet would wait no less.
pub(crate) const WAITS: Waits = Waits {
    hold: RENDER_HOLD_MAX,
    quiet: std::time::Duration::from_millis(1),
    most: std::time::Duration::from_millis(4),
    after_input: std::time::Duration::from_millis(50),
};

/// The most rows of the live screen a snapshot carries while the view is scrolled back
/// (`Terminal::read_live`), the rows a hosted session's state is read from (ADR 0121).
pub const LIVE_ROWS_MAX: u16 = 40;
/// The most bytes of each such row, cut on a character's boundary.
pub const LIVE_ROW_BYTES_MAX: usize = 1024;
/// The most bytes of the screen and scrollback copy mode reads (ADR 0203); past it the oldest
/// rows are left out.
pub const COPY_BYTES_MAX: usize = 64 << 20;
/// The most bytes read from the PTY at once.
pub(crate) const READ_CHUNK: usize = 64 << 10;
/// The most bytes, and the longest time, parsed before the thread answers the UI's requests
/// and sends a snapshot again.
pub(crate) const PARSE_SLICE: usize = 1 << 20;
pub(crate) const PARSE_TIME: std::time::Duration = std::time::Duration::from_millis(4);
/// Replies to the program are dropped while this many reply bytes wait to be written.
pub(crate) const REPLIES_PENDING_MAX: usize = 64 << 10;
/// What the library keeps of a sequence it does not know (oso's own, from step 10).
pub(crate) const UNKNOWN_SEQUENCE_MAX: usize = 4096;
/// The most of a title or a directory read from the library.
pub(crate) const TERMINAL_STRING_MAX: usize = 4096;
/// The longest OSC 7 URI taken; a longer one is dropped.
pub(crate) const DIRECTORY_MAX: usize = 4096;
/// The most bytes of one cell's grapheme cluster: the library keeps a code point and at most
/// 64 more, of at most 4 bytes each, so every cluster fits.
pub(crate) const GRAPHEME_MAX: usize = 260;
/// Effects raised but not taken yet are dropped past this many.
pub(crate) const EFFECTS_PENDING_MAX: usize = 1024;
/// The most a Kitty graphics command may buffer (ADR 0120, step 1's condition 4).
pub(crate) const KITTY_APC_MAX: usize = 16 << 20;
/// The largest OSC 52 write taken; a larger one is dropped.
pub(crate) const CLIPBOARD_WRITE_MAX: usize = 1 << 20;
/// The most of a sequence the program has not finished that a terminal keeps, so that a
/// restart carries it (ADR 0120, step 11): an OSC 52 write fits. A longer one is ended
/// with CAN at the restart.
pub(crate) const CONTINUATION_MAX: usize = 2 << 20;
/// The longest a terminal reads nothing after an export for a restart, if neither
/// the restart nor its failure comes (ADR 0120, step 11).
pub(crate) const PAUSE_MAX: std::time::Duration = std::time::Duration::from_secs(60);
/// The longest OSC 8 link target a snapshot or a copy carries; a cell with a longer one has no
/// link. Targets past the opener's 2048 bytes are copied, not opened (ADR 0120, as amended).
pub(crate) const LINK_MAX: usize = 8 << 10;
/// Text a sequence carries for oso to show is cut to this many bytes.
pub(crate) const TEXT_MAX: usize = 256;
/// The most events one snapshot carries; the rest are counted.
pub(crate) const EVENTS_MAX: usize = 256;
/// The smallest grid: a wide character always fits, with room to spare. Narrower terminals
/// get 4 columns (ADR 0120).
pub(crate) const MIN_COLUMNS: u16 = 4;
pub(crate) const MIN_ROWS: u16 = 1;
/// The largest grid.
pub(crate) const MAX_COLUMNS: u16 = 1000;
pub(crate) const MAX_ROWS: u16 = 500;

/// `size` within the grid's limits.
pub(crate) fn clamp(size: Size) -> Size {
    Size {
        columns: size.columns.clamp(MIN_COLUMNS, MAX_COLUMNS),
        rows: size.rows.clamp(MIN_ROWS, MAX_ROWS),
        ..size
    }
}
