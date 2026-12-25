//! Which places of a native session's rows are drawn as pictures (ADR 0355): the tools' icons, the
//! icons of the files calls work on, and the marks of how calls go, kept for each row as it was drawn
//! last, so that a frame finds those in view.
//!
//! Must not depend on: key presses or how a frame is drawn, nor which picture a sign has.
//!
//! - `[ui] marks` decides whether a row has room for its icons, so when it changes, the rows of calls
//!   and of thinking are drawn again.
//! - A frame costs what is in view: the rows between its first and last byte that have signs.

use std::collections::BTreeMap;
use std::ops::Range;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use super::{Native, NativeSessions, draw};
use crate::app::App;
use crate::sessions::native::render::{self, Rendered, Sign};
use crate::sessions::native::rows::{Kind, Row, RowChange};

/// The signs of a session's rows.
#[derive(Debug, Default)]
pub(super) struct Signs {
    /// Whether its rows are drawn with pictures.
    pictures: bool,
    /// By row, each sign at its byte of the row's text.
    rows: BTreeMap<usize, Vec<(usize, Sign)>>,
}

impl Signs {
    /// None yet, for rows drawn with `pictures` or with marks as text.
    pub(super) fn new(pictures: bool) -> Self {
        Self {
            pictures,
            rows: BTreeMap::new(),
        }
    }

    /// Row `at` was drawn as `rendered`.
    pub(super) fn drawn(&mut self, at: usize, rendered: &Rendered) {
        match rendered.signs.as_ref().filter(|signs| !signs.is_empty()) {
            Some(signs) => {
                self.rows.insert(at, signs.clone());
            }
            None => {
                self.rows.remove(&at);
            }
        }
    }
}

impl Native {
    /// `row` as this session draws it, `width` cells wide.
    pub(super) fn rendered(&self, row: &Row, width: usize) -> Rendered {
        render::render_with(row, self.rows.directory(), (width, self.signs.pictures))
    }
}

impl NativeSessions {
    /// Gives `each` the signs between the bytes `shown` of `buffer`, in order, each at its byte
    /// there, if it is a transcript.
    pub(in crate::app) fn signs_in(
        &self,
        buffer: BufferId,
        shown: Range<usize>,
        mut each: impl FnMut(usize, &Sign),
    ) {
        let mut natives = self.map.values().chain(self.aside.values());
        let Some(native) = natives.find(|native| native.buffer == buffer) else {
            return;
        };
        let Some(first) = native.placed.row_at(shown.start) else {
            return;
        };
        for (at, signs) in native.signs.rows.range(first..) {
            let start = native.placed.start(*at);
            if start >= shown.end {
                return;
            }
            for (byte, sign) in signs {
                if shown.contains(&(start + byte)) {
                    each(start + byte, sign);
                }
            }
        }
    }
}

impl App {
    /// After each event: the sessions' rows are drawn again if `[ui] marks` is another.
    pub(super) fn sync_native_signs(&mut self) {
        let pictures = self.configuration.marks_as_images();
        let natives = &mut self.hosting.natives;
        let mut any = false;
        for native in natives.map.values_mut().chain(natives.aside.values_mut()) {
            any |= sync(&mut self.editor, native, pictures);
        }
        if any {
            self.request_redraw();
        }
    }
}

/// Draws `native`'s rows that have signs again if they were not drawn with `pictures`. Whether any
/// was.
fn sync(editor: &mut Editor, native: &mut Native, pictures: bool) -> bool {
    if native.signs.pictures == pictures {
        return false;
    }
    native.signs.pictures = pictures;
    let rows = native.rows.rows().iter().enumerate();
    let signed = rows.filter(|(_, row)| matches!(row.kind, Kind::Tools(_) | Kind::Thinking { .. }));
    let signed: Vec<_> = signed.map(|(at, _)| RowChange::Changed(at)).collect();
    let any = !signed.is_empty();
    // Its answer is of the messages being sent.
    let _ = draw(editor, native, signed);
    any
}

#[cfg(test)]
mod tests;
