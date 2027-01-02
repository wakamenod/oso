//! The chip that says what waits for the person (ADR 0121, ADR 0315, as amended): the mark, who waits, for
//! what, how many more do, and the key that goes there, on a request's ground (ADR 0353).
//!
//! Must not depend on: a status or the editor; it lays out a sign in cells.
//!
//! - **A narrow row** takes its word, then cells of its name, then the name, whose place the count of all that wait
//!   takes, and last the key, where the row has no room to read its own name by it. The mark and the count stay.
//! - **Blinked off** it has no ground and no mark; its words stay, in the same cells.

use oso_core::editor::{SignKind, WaitSign};
use oso_core::minibuffer::{cells_of, cut_to};
use oso_render::{Face, Span};

use super::{AT_AGENT, AT_CHIP, AT_CHIP_GAP, AT_DONE, GAP, HEADER_SPANS, again, blank};

/// The spans it is drawn in.
pub(super) const CHIP_SPANS: usize = 11;
/// Where its mark is among them.
pub(super) const CHIP_MARK: usize = 1;

/// The fewest cells a name is cut to.
const LEAST_NAME: usize = 6;

/// The cells a window's own name needs to be told from another.
const READABLE_NAME: usize = 8;

/// A sign as a row has room for it.
#[derive(Clone, Copy)]
pub(super) struct Chip<'a> {
    sign: &'a WaitSign,
    /// The name with its cut, or the count of all that wait.
    name: (&'a str, &'static str),
    word: &'static str,
    more: &'a str,
    key: &'static str,
    /// The row has no room for it at all.
    gone: bool,
}

impl<'a> Chip<'a> {
    pub(super) fn of(sign: &'a WaitSign) -> Self {
        Self {
            sign,
            name: (sign.name(), ""),
            word: sign.word(),
            more: sign.more(),
            key: sign.key(),
            gone: false,
        }
    }

    /// Whether it says anything.
    pub(super) fn shows(&self) -> bool {
        !self.gone && !self.sign.is_empty()
    }

    /// Its spans, in the row's `plain` face where it has no ground.
    pub(super) fn spans(&self, plain: Face) -> [Span<'a>; CHIP_SPANS] {
        let mut spans = blank(plain);
        if !self.shows() {
            return spans;
        }
        let ground = if self.sign.is_dark() {
            plain
        } else {
            self.ground_face()
        };
        let (mark, title, word) = match self.sign.kind() {
            SignKind::Waits => (Face::SessionAlert, Face::RequestTitle, Face::SessionQuiet),
            SignKind::Told { failed: false } => {
                (Face::TellTitle, Face::TellTitle, Face::SessionQuiet)
            }
            SignKind::Told { failed: true } => {
                (Face::TellFailed, Face::TellTitle, Face::TellFailed)
            }
        };
        let span = |text, face| Span { text, face };
        let gap = |text: &str| if text.is_empty() { "" } else { " " };
        spans = [
            span(" ", ground),
            span(self.sign.mark_drawn(), mark),
            // The mark fills its two cells where marks draw as images.
            span(" ", ground),
            span(self.name.0, title),
            span(self.name.1, title),
            span(gap(self.word), ground),
            span(self.word, word),
            span(self.more, Face::SessionQuiet),
            span(if self.key.is_empty() { "" } else { GAP }, ground),
            span(self.key, Face::Key),
            span(" ", ground),
        ];
        spans
    }

    /// The face of its ground: a request's, or a notice's (ADR 0393).
    pub(super) fn ground_face(&self) -> Face {
        match self.sign.kind() {
            SignKind::Waits => Face::Request,
            SignKind::Told { .. } => Face::Tell,
        }
    }

    /// Its cells.
    pub(super) fn cells(&self) -> usize {
        let spans = self.spans(Face::Text);
        spans.iter().map(|span| cells_of(span.text)).sum()
    }

    /// Its cells with the gap after it, or none.
    pub(super) fn taken(&self) -> usize {
        match self.cells() {
            0 => 0,
            cells => cells + GAP.len(),
        }
    }

    pub(super) fn drop_word(&mut self) {
        self.word = "";
    }

    pub(super) fn drop_key(&mut self) {
        self.key = "";
    }

    /// Drops its key where a row `over` cells too full would cut its own name of `name` cells past reading.
    pub(super) fn make_room(&mut self, name: usize, over: usize) {
        if over > 0 && name.saturating_sub(over) < name.min(READABLE_NAME) {
            self.drop_key();
        }
    }

    pub(super) fn drop_all(&mut self) {
        self.gone = true;
    }

    /// Takes `over` cells off its name, or the name where that leaves too little of it to read.
    pub(super) fn cut_name(&mut self, over: usize) {
        if over == 0 || !self.shows() {
            return;
        }
        let name = self.sign.name();
        self.name = match cells_of(name).checked_sub(over) {
            Some(room) if room >= LEAST_NAME => cut_to(name, room),
            _ => {
                self.more = "";
                (self.sign.total(), "")
            }
        };
    }

    /// Where its ground goes in a row it starts at `column` of: its first column and its cells, or
    /// nowhere while it says nothing or blinks off.
    pub(super) fn ground(&self, column: usize) -> Option<(usize, usize)> {
        (self.shows() && !self.sign.is_dark()).then(|| (column, self.cells()))
    }
}

/// Puts `chip`, with the gap after it, and the frame's `marks` into their places in `spans`.
pub(super) fn place_frame<'a>(
    spans: &mut [Span<'a>; HEADER_SPANS],
    (chip, marks): (&Chip<'a>, &[Span<'a>; 3]),
    plain: Face,
) {
    for (at, mark) in (AT_AGENT..=AT_DONE).zip(marks) {
        spans[at] = again(mark);
    }
    for (place, span) in spans[AT_CHIP..].iter_mut().zip(chip.spans(plain)) {
        *place = span;
    }
    let text = if chip.shows() { GAP } else { "" };
    spans[AT_CHIP_GAP] = Span { text, face: plain };
}

#[cfg(test)]
mod tests;
