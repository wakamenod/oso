//! What the UI reads of a terminal: the rows that changed since the last snapshot, the
//! cursor, the modes input depends on, and the events in between (ADR 0120, Q4); and what it
//! asks of the view and sends of the mouse (`Scroll`, `Pointer`). The grid is
//! as the engine placed it; oso does not measure widths again.
//!
//! Must not depend on: the engine, the policy or the thread.

pub(crate) mod links;

use std::ops::Range;
use std::sync::Arc;

use oso_core::key::Modifiers;
use oso_platform::process::pty::Size;

use crate::event::Event;

/// One handoff from a terminal's thread to the UI. Only the rows that changed are in it; the
/// UI keeps the rest from earlier snapshots. A size change sends every row.
#[derive(Debug)]
pub struct Snapshot {
    pub size: Size,
    /// The changed rows, by index from the top of the screen, each a full row.
    pub rows: Vec<Row>,
    pub cursor: Cursor,
    pub modes: Modes,
    /// The program reads a password: the PTY has echo off with line editing on, now or at a
    /// moment since the last snapshot, so one typed and entered between two is still seen
    /// (ADR 0120, Q17). A program that reads keys raw does not count.
    pub echo_off: bool,
    /// A job runs in the foreground: the terminal's foreground process group is not its
    /// child's own, as when a shell waits for a command (ADR 0133). Seen when the thread looks
    /// at the PTY's flags; false where the system cannot say, or for a child that starts
    /// programs in its own group, as `sh -c` does.
    pub foreground_job: bool,
    /// Lines in the scrollback, above the screen.
    pub history: usize,
    /// Lines the view is scrolled back from the bottom, 0 at the bottom. While it is not 0,
    /// `rows` and `cursor` are of the lines scrolled to, and output keeps the view on them.
    pub scrolled: usize,
    /// The live screen's last non-empty rows, as `Terminal::read_live` asked: top first, each
    /// without trailing spaces and cut at `limits::LIVE_ROW_BYTES_MAX` on a character
    /// boundary. `Some` only while the view is scrolled back and output, a resize or the view
    /// leaving the bottom changed what they may be since the last snapshot that carried them.
    /// At the bottom it is `None`: `rows` are the live screen.
    pub live: Option<Vec<String>>,
    pub events: Vec<Event>,
    /// Events left out because a snapshot holds at most 256.
    pub dropped_events: u32,
    /// The screen and the scrollback as text, as `Terminal::read_copy` asked, in the first
    /// snapshot sent after the thread read them (ADR 0203).
    pub copied: Option<Box<Copied>>,
}

/// The screen in use and its scrollback as copy mode reads them (ADR 0203): logical lines,
/// soft-wrapped rows joined into the line they continue, trailing spaces dropped from each,
/// `\n` between them and none after the last, and no blank lines at the end. At most
/// `limits::COPY_BYTES_MAX` bytes: the oldest rows are left out first. On the alternate
/// screen it is that screen only, which has no scrollback.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    /// The `ask` given to `Terminal::read_copy`.
    pub ask: u64,
    pub text: String,
    /// Where the view's first row starts, as the snapshot it answers showed it.
    pub view_top: Place,
    /// Where the terminal's cursor stands, shown or hidden: before the character in its cell,
    /// or at the end of its line when that cell is past it. `None` when the library could not
    /// read the cell.
    pub cursor: Option<Place>,
    /// The rows of the scrollback left out, oldest first, to keep within the bound.
    pub cut: usize,
    /// Where the region asked with the copy starts and ends, its last cell's character
    /// included; `None` when none was asked or its cells were not read.
    pub region: Option<[Place; 2]>,
    /// Where each prompt's input starts, past the prompt's own characters, oldest first, as
    /// OSC 133 marks them: at most the newest 1000.
    pub prompts: Vec<Place>,
    /// The text's looks other than the default, as byte ranges of `text` in order, as the
    /// terminal's cells had them (ADR 0268, step 2). A line feed with a look ends a line whose
    /// trailing spaces had a background: that background runs to the row's end.
    pub looks: Vec<(Range<usize>, Look)>,
    /// The terminal's columns when it was read, where the copy's rows break.
    pub columns: u16,
    /// The text's OSC 8 links, as byte ranges of `text` in order, each with its target, as
    /// [`Link`]'s are.
    pub links: Vec<(Range<usize>, Arc<str>)>,
}

/// What a run of a copy's text looks like, as its cells had it: a [`Cell`] but its character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub fg: Color,
    pub bg: Color,
    pub underline_color: Color,
    pub underline: Underline,
    pub attrs: Attrs,
}

impl Look {
    /// The look of a line's end after it: its background alone, or `None` for the default.
    /// Inverse keeps its foreground, which it draws as the background.
    pub(crate) fn extended(self) -> Option<Look> {
        let inverse = self.attrs.contains(Attrs::INVERSE);
        let look = Look {
            bg: self.bg,
            fg: if inverse { self.fg } else { Color::Default },
            attrs: if inverse {
                Attrs::INVERSE
            } else {
                Attrs::default()
            },
            ..Look::default()
        };
        (look != Look::default()).then_some(look)
    }
}

/// A cell of the whole screen in use: its row, 0 the oldest the scrollback keeps, and its
/// column, as copy mode asks a region with it (ADR 0203).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ScreenCell {
    pub row: usize,
    pub column: u16,
}

/// A place in [`Copied::text`]: a line, from 0, and a byte in it, on a character's boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub line: usize,
    pub byte: usize,
}

impl Snapshot {
    pub(crate) fn new(size: Size) -> Snapshot {
        Snapshot {
            size,
            rows: Vec::new(),
            cursor: Cursor::default(),
            modes: Modes::default(),
            echo_off: false,
            foreground_job: false,
            history: 0,
            scrolled: 0,
            live: None,
            events: Vec::new(),
            dropped_events: 0,
            copied: None,
        }
    }

    /// Empties it for reuse, keeping its rows' allocations in `spare`.
    pub(crate) fn clear(&mut self, spare: &mut Vec<Row>) {
        spare.append(&mut self.rows);
        self.live = None;
        self.events.clear();
        self.dropped_events = 0;
        self.copied = None;
    }
}

/// One screen row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub index: u16,
    pub cells: Vec<Cell>,
    /// The row's line goes on in the next row: a soft wrap.
    pub wrapped: bool,
    /// The text of every cell that holds more than one code point, one after another.
    pub text: String,
    /// Each such cell's column and its text's bytes in `text`, by column.
    pub graphemes: Vec<(u16, Range<u32>)>,
    /// The runs of cells an OSC 8 link covers, in column order; none on most rows.
    pub links: Vec<Link>,
}

/// A run of a row's cells that one OSC 8 link covers, and its target: UTF-8 of at most 8 KiB
/// with no control, bidi or invisible character, shared by the terminal's cells that hold it
/// (ADR 0120, "OSC 52 writes and links, as amended").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub columns: Range<u16>,
    pub target: Arc<str>,
}

/// A cell. The second cell of a wide character is `Attrs::WIDE_SPACER`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    /// The first code point, or `' '` for an empty cell.
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub underline_color: Color,
    pub underline: Underline,
    pub attrs: Attrs,
}

impl Default for Cell {
    fn default() -> Cell {
        Cell {
            ch: ' ',
            fg: Color::Default,
            bg: Color::Default,
            underline_color: Color::Default,
            underline: Underline::None,
            attrs: Attrs::default(),
        }
    }
}

/// A cell's color as the program set it. The theme draws `Default` and the 16 named colors;
/// the rest are drawn as given (ADR 0120).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Default,
    Indexed(u8),
    Rgb(Rgb),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// The theme's colors a terminal answers color queries from (OSC 4, 10, 11 and 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Option<Rgb>,
    /// `terminal-color-0` to `terminal-color-15`.
    pub ansi: [Rgb; 16],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// A cell's attributes, as a set of flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Attrs(u16);

impl Attrs {
    pub const BOLD: Attrs = Attrs(1 << 0);
    pub const DIM: Attrs = Attrs(1 << 1);
    pub const ITALIC: Attrs = Attrs(1 << 2);
    pub const BLINK: Attrs = Attrs(1 << 3);
    pub const INVERSE: Attrs = Attrs(1 << 4);
    pub const HIDDEN: Attrs = Attrs(1 << 5);
    pub const STRIKE: Attrs = Attrs(1 << 6);
    pub const OVERLINE: Attrs = Attrs(1 << 7);
    /// The first cell of a wide character.
    pub const WIDE: Attrs = Attrs(1 << 8);
    /// The cell after a wide character's first.
    pub const WIDE_SPACER: Attrs = Attrs(1 << 9);
    /// The cell holds more than one code point; its text is in `Row::text`, at the
    /// range `Row::graphemes` gives for its column.
    pub const GRAPHEME: Attrs = Attrs(1 << 10);

    /// Whether every flag of `other` is set.
    pub fn contains(self, other: Attrs) -> bool {
        self.0 & other.0 == other.0
    }

    pub(crate) fn with(self, other: Attrs) -> Attrs {
        Attrs(self.0 | other.0)
    }

    pub(crate) fn without(self, other: Attrs) -> Attrs {
        Attrs(self.0 & !other.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub row: u16,
    pub column: u16,
    pub visible: bool,
    pub blinking: bool,
    pub shape: CursorShape,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    #[default]
    Block,
    HollowBlock,
    Bar,
    Underline,
}

/// The modes oso's input and drawing depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    pub alternate_screen: bool,
    pub application_cursor: bool,
    pub bracketed_paste: bool,
    pub focus_reports: bool,
    pub mouse: Mouse,
    pub sgr_mouse: bool,
    /// On the alternate screen, the wheel is wanted as `↑` and `↓` while the program asked
    /// for no mouse reports (mode 1007); the UI sends them as keys.
    pub alternate_scroll: bool,
    /// The kitty keyboard protocol's flags the program pushed; 0 for none.
    pub kitty_keyboard: u8,
}

/// The mouse over a terminal, for its program (ADR 0120, step 4b-2). The terminal's thread
/// encodes it against the modes the program has by then: a report in any mode and format
/// libghostty-vt knows (9, 1000, 1002, 1003; 1005, 1006, 1015, 1016), and nothing while the
/// program asked for none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointer {
    pub action: PointerAction,
    /// The cell under the pointer, from the top left of the terminal's screen.
    pub column: u16,
    pub row: u16,
    /// The pointer in pixels from the top left of the terminal's screen, for the pixel
    /// format (1016). The thread keeps it inside the cell at `column` and `row`.
    pub x: u32,
    pub y: u32,
    pub modifiers: Modifiers,
}

/// What the mouse did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerAction {
    Press(Button),
    Release(Button),
    /// The pointer moved, with the buttons held as the presses and releases sent say.
    Motion,
}

/// A mouse button, or a notch of the wheel, which is pressed and never released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
}

impl Button {
    /// Whether this is a notch of the wheel.
    pub(crate) fn is_wheel(self) -> bool {
        matches!(
            self,
            Button::WheelUp | Button::WheelDown | Button::WheelLeft | Button::WheelRight
        )
    }
}

/// How `Terminal::scroll` moves the view over the scrollback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    /// By this many lines: negative is up, into the scrollback.
    Lines(isize),
    /// To the bottom, the live screen.
    Bottom,
}

/// Which mouse reports the program asked for: presses (9 and 1000), drags (1002) or every
/// motion (1003).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mouse {
    #[default]
    Off,
    Click,
    Drag,
    Motion,
}
