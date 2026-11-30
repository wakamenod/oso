//! The terminal engine behind a trait (ADR 0120): it parses a program's output into a grid,
//! fills snapshots from the rows that changed, encodes keys against the program's modes,
//! moves the view over the scrollback, reads the live screen's rows as text wherever the view
//! is, reads the whole screen and its scrollback as text for copy mode (ADR 0203), and reports
//! what the output asks of oso as effects,
//! which the policy judges. libghostty-vt is the one engine; the trait keeps another
//! possible, such as one in a helper process.
//!
//! Must not depend on: the policy or the thread. All of the crate's `unsafe` is in `ghostty`'s
//! `ffi` and `raw`.

use oso_core::key::KeyPress;
use oso_platform::process::pty::Size;

use crate::event::Progress;
use crate::limits;
use crate::snapshot::{Button, Pointer};
use crate::snapshot::{Copied, Modes, Palette, Row, ScreenCell, Scroll, Snapshot};

#[cfg(unix)]
pub(crate) mod ghostty;

/// A terminal engine. It runs on one thread, its terminal's, and never leaves it.
pub(crate) trait Engine {
    /// Parses program output. Effects it raises wait for `take_effects`.
    fn feed(&mut self, bytes: &[u8]);

    /// Resizes the grid; the size is clamped to the limits already.
    fn resize(&mut self, size: Size);

    /// The theme's colors, for drawing defaults and for answering color queries.
    fn set_palette(&mut self, palette: &Palette);

    /// Puts the rows changed since the last call into `out.rows`, reusing rows from `spare`,
    /// and sets its size, cursor, modes, history and how far the view is scrolled back.
    /// Returns whether any of that changed.
    fn snapshot(&mut self, out: &mut Snapshot, spare: &mut Vec<Row>) -> bool;

    /// Encodes a key into `out` against the modes the program has set by now; returns how
    /// many bytes it took, 0 for a key that sends nothing.
    fn encode_key(&mut self, key: KeyPress, out: &mut [u8; limits::KEY_BYTES_MAX]) -> usize;

    /// Encodes the mouse's `pointer` into `out` as a report in the mode and format the program
    /// has set by now, with `held` the button the presses sent hold down; returns how many
    /// bytes it took, 0 when the program asked for no such report.
    fn encode_pointer(
        &mut self,
        pointer: Pointer,
        held: Option<Button>,
        out: &mut [u8; limits::KEY_BYTES_MAX],
    ) -> usize;

    /// Moves the view over the scrollback. Output while scrolled back keeps the view on the
    /// lines it shows.
    fn scroll(&mut self, scroll: Scroll);

    /// The modes as the program has them now, not as the last snapshot read them.
    fn modes(&self) -> Modes;

    /// The live screen's last `most` non-empty rows as text into `out`, emptied first, top
    /// first, wherever the view is scrolled: each without trailing spaces and at most
    /// `limits::LIVE_ROW_BYTES_MAX` bytes. False if the engine could not read them; `out` is
    /// then empty.
    fn live_rows(&mut self, most: usize, out: &mut Vec<String>) -> bool;

    /// The screen in use and its scrollback as copy mode reads them, at most `max` bytes, the
    /// oldest rows left out first, with `region`'s cells placed and `ask` 0 for the caller to
    /// set. An empty copy with no cursor if the engine could not read them.
    fn copy(&mut self, max: usize, region: Option<[ScreenCell; 2]>) -> Copied;

    /// Moves the effects raised since the last call into `out`.
    fn take_effects(&mut self, out: &mut Vec<Effect>);
}

/// Something the output asked for, before the policy judges it. Text is the bytes the
/// program sent, not yet cleaned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Bytes the engine would write back to the program: device and mode reports.
    Reply(Vec<u8>),
    Bell,
    Title(Vec<u8>),
    Directory(Vec<u8>),
    Notification {
        title: Vec<u8>,
        body: Vec<u8>,
    },
    Progress(Progress),
    /// An OSC 133 mark.
    Prompt(PromptMark),
    ClipboardWrite(Vec<u8>),
    /// An OSC or APC the engine does not know, at most 4 KiB of it.
    Unknown(Vec<u8>),
    /// A synchronized update (mode 2026) began (true) or ended (false). The engine raises
    /// at most an end and a beginning per take, after the other effects, and never drops one.
    Hold(bool),
}

/// OSC 133's marks as the engine reads them: a command line is still raw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PromptMark {
    Start,
    Input,
    Output(Vec<u8>),
    End(Option<i32>),
}
