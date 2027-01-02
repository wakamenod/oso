//! A native session's compaction under way in the app (ADR 0165, "A compaction under way"): its
//! line at the transcript's end, which says another second each second while a window shows the
//! transcript, the modeline's word, and the note a failed one leaves. The rules are
//! `sessions::native::compacting`'s.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - The line is put after each batch of events, as a row may have come before it, and at its
//!   process's end, which ends it. Out of sight it waits: the next batch or second in sight puts
//!   it again.
//! - The state is the status line's (`status`), as `system/status` says it, and the modeline's
//!   note says `compacting` while it lasts (`note`).

use std::time::Instant;

use oso_core::editor::Editor;

use super::{Native, draw, put_tail};
use crate::app::App;
use crate::sessions::driver::event::Event;
use crate::sessions::native::compacting::{self, Compacting, FAILED, Moved};
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

/// A native session's compaction, and whether one that failed waits to be said.
#[derive(Debug, Default)]
pub(super) struct Shown {
    pub(super) state: Compacting,
    failed: bool,
}

/// Folds `event` into `native`'s compaction: whether one started or ended, which the modeline
/// says.
pub(super) fn compacting_event(native: &mut Native, event: &Event) -> bool {
    let shown = &mut native.status.compacting;
    match shown.state.event(event, Instant::now()) {
        Moved::Nothing => false,
        Moved::Started => true,
        Moved::Ended { failed } => {
            shown.failed |= failed;
            true
        }
    }
}

impl App {
    /// After rows of native session `key` came: puts its compaction line as it is now, after the note of one
    /// that failed, if one did, and its notice. Whether its buffer changed.
    pub(super) fn draw_after_rows(&mut self, key: SessionKey) -> bool {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return false;
        };
        let notice = super::notice::after_rows(&mut self.editor, native);
        after_events(&mut self.editor, native, Instant::now()) || notice
    }

    /// Native session `key`'s process ended: a compaction under way is over, and its line goes.
    pub(super) fn compacting_ended(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if native.status.compacting.state.ended() {
            put_line(&mut self.editor, native, Instant::now());
            self.native_note_changed(key);
        }
    }

    /// When the line of a compaction in sight says another second, if one is under way.
    pub(super) fn compacting_deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        // Windows are looked at only for a compaction under way.
        (self.hosting.natives.map.values())
            .filter_map(|native| Some((native.status.compacting.state.due(now)?, native)))
            .filter(|(_, native)| self.shown_buffer(native))
            .map(|(due, _)| due)
            .min()
    }

    /// Puts the line of each compaction in sight that says another second at `now`.
    pub(super) fn compacting_due(&mut self, now: Instant) {
        let due: Vec<SessionKey> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| native.status.compacting.state.under_way())
            .filter(|(_, native)| self.shown_buffer(native))
            .map(|(key, _)| *key)
            .collect();
        let mut drew = false;
        for key in due {
            if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                drew |= put_line(&mut self.editor, native, now);
            }
        }
        if drew {
            self.request_redraw();
        }
    }

    /// Whether a window shows `native`'s transcript.
    fn shown_buffer(&self, native: &Native) -> bool {
        (self.editor.windows()).any(|window| window.buffer() == native.buffer)
    }
}

/// After a batch of `native`'s events: the note of a compaction that failed, if one did, then its
/// line as it is at `now`. Whether its buffer changed.
pub(super) fn after_events(editor: &mut Editor, native: &mut Native, now: Instant) -> bool {
    let mut drew = false;
    if std::mem::take(&mut native.status.compacting.failed) {
        let change = native.rows.note(FAILED);
        drew = draw(editor, native, [change]);
    }
    put_line(editor, native, now) || drew
}

/// Puts `native`'s compaction line as it is at `now`: none once none is under way. Whether it
/// changed.
fn put_line(editor: &mut Editor, native: &mut Native, now: Instant) -> bool {
    // Its buffer may be killed, and the session not swept yet.
    if editor.buffer(native.buffer).is_none() {
        return false;
    }
    let gap = native.rows.gap_next() || native.rows.sending().len() > 0;
    let rendered = compacting::line(native.status.compacting.state.seconds(now), gap);
    let runs = rendered.runs();
    put_tail(editor, native, Part::Working, rendered.text, runs)
}

#[cfg(test)]
mod tests;
