//! Why a call took no answer of a key, said in its line (ADR 0353, "The keys' row"), and whether its
//! block's title is in view, which that line then does not say again.
//!
//! Must not depend on: which answers count; the gate and the keys say why, and this shows it.
//!
//! - A refusal shows until the person's next key, and over no row that is read, as a toast would be.
//! - The line has as many rows with it as without.

use oso_core::editor::Editor;
use oso_core::window::DockSlot;

use super::gate::Refusal;
use super::read::uncovered;
use crate::app::App;
use crate::app::sessions::hosting::native::Native;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::worker::SessionKey;

/// What a call's line says of an answer whose wait is not over.
pub(super) const TOO_SOON: &str = "Too soon: press it again";

/// What it says of an answer to what no frame showed yet.
pub(super) const NOT_DRAWN: &str = "Not drawn yet: press it again";

impl Refusal {
    /// The same in few words, for a call's line.
    pub(super) fn shortly(self) -> &'static str {
        match self {
            Self::Macro => "A macro does not answer",
            Self::NotCurrent | Self::Wait => TOO_SOON,
            Self::NotDrawn => NOT_DRAWN,
            Self::Cut => "The window is too small",
            Self::Dictation => "Wait for the dictation",
        }
    }
}

impl App {
    /// Session `key`'s call took no answer of the key pressed last: its line says so, `shortly`, until
    /// the person's next key, over no row that is read; where the line does not show whole, or has no
    /// room for it, the echo area says it in full, `why`. `*Messages*` has that either way.
    pub(super) fn refuse(
        &mut self,
        key: SessionKey,
        shortly: &'static str,
        why: impl Into<String>,
    ) {
        let why = why.into();
        let typed = self.person_typed_at().last;
        let whole = self.line_shows_all(key);
        if let Some(waiting) = self.hosting.natives.permissions.requests.waiting(key) {
            waiting.refused = Some((shortly, typed));
        }
        self.draw_line(key);
        let waiting = self.hosting.natives.permissions.requests.waiting(key);
        let said = waiting.is_some_and(|waiting| {
            let said = whole && waiting.says_refusal();
            if !said {
                waiting.refused = None;
            }
            said
        });
        match said {
            true => self.editor.note(why),
            false => self.editor.message(why),
        }
    }

    /// Why session `key`'s call took no answer of the person's last key, in few words, if it did not.
    pub(super) fn refused(&self, key: SessionKey) -> Option<&'static str> {
        let waiting = self.hosting.natives.permissions.requests.of(key)?;
        let (why, typed) = waiting.refused?;
        (typed == self.person_typed_at().last).then_some(why)
    }

    /// Whether session `key`'s block's title is in view, as [`title_shows`] says.
    pub(super) fn title_in_view(&self, key: SessionKey) -> bool {
        let native = self.hosting.natives.map.get(&key);
        native.is_some_and(|native| title_shows(&self.editor, native))
    }
}

/// Whether the window that carries `native`'s line shows its block's title, whole, above what lies over
/// the bottom of its text. By the pixels of the rows before it: a session's room is one row and less
/// than a cell, and a picture one row and many cells.
pub(super) fn title_shows(editor: &Editor, native: &Native) -> bool {
    let shown = || {
        let (id, regions) = carrier(editor, native.buffer, DockSlot::Request)?;
        let window = editor.window_by_id(id)?;
        let display = editor.buffer(native.buffer)?.display();
        let title = window.row_of(&display, super::head::first(native));
        let top = window.top_row(&display);
        let rows = uncovered(editor, native.buffer, regions);
        let past = window.row_count(&display) - editor.rows_past(id, rows);
        Some((top..past).contains(&title))
    };
    shown().unwrap_or(false)
}
