//! The window of previews (ADR 0360, step 3): what its commands ask of the host, a file's named
//! previews as rows, and the buffer that lists them.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host chooses the preview and opens the window.
//!
//! - The previews are the definitions the worker reported: nothing is parsed here, and a buffer
//!   that may hold secrets has none.
//! - The list's buffer is internal, read-only and withheld from agents, and is killed as a
//!   person's buffer is.

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::selection::SelectionSet;
use crate::syntax::{DefunKind, Highlights};

/// The most previews of a file.
const MAX_PREVIEWS: usize = 500;

/// The most bytes read of a preview's name.
const NAME_BYTES: usize = 200;

/// What a command asks of the host for the window of previews.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewRequest {
    /// List those of the selected window's file beside it.
    Open,
    /// Choose the one after or, if not `forward`, before.
    Step { forward: bool },
    /// Go to the chosen one in the code.
    Visit,
}

/// A file's named preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedPreview {
    /// Its name on one row, escaped; empty if it has none.
    pub name: String,
    /// The line it starts on, from 1.
    pub line: usize,
    /// Its first byte, and the byte after its last.
    pub start: usize,
    pub end: usize,
}

/// What the editor knows of the window of previews.
#[derive(Debug, Default)]
pub(super) struct Previews {
    requests: Vec<PreviewRequest>,
    /// The list's buffer, and the file its header names.
    label: Option<(BufferId, String)>,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_preview(&mut self, request: PreviewRequest) {
        self.previews.requests.push(request);
    }

    /// What commands asked of the host for previews, oldest first.
    pub fn take_preview_requests(&mut self) -> Vec<PreviewRequest> {
        std::mem::take(&mut self.previews.requests)
    }

    /// The previews in `buffer`, in its order, as its grammar found them last; `None` where no
    /// definitions are known: before the first report, and in one that may hold secrets.
    pub fn named_previews(&self, buffer: BufferId) -> Option<Vec<NamedPreview>> {
        let buffer = self.buffer(buffer)?;
        let text = buffer.text();
        let previews = (buffer.defuns()?.iter())
            .filter(|defun| defun.kind == DefunKind::Preview)
            .take(MAX_PREVIEWS)
            .map(|defun| {
                let end = defun.name.end.min(defun.name.start + NAME_BYTES);
                NamedPreview {
                    name: super::messages::row_text(&text.slice(defun.name.start..end).to_string()),
                    line: text.offset_to_point(defun.range.start).row + 1,
                    start: defun.range.start,
                    end: defun.range.end,
                }
            });
        Some(previews.collect())
    }

    /// Adds the buffer that lists previews: internal, read-only and withheld from agents. Shown
    /// in no window yet.
    pub fn add_previews(&mut self) -> BufferId {
        let id = self.add_internal_buffer("*previews*", Mode::Previews);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        id
    }

    /// Writes the list `id` of the previews of the file `of`, with its `highlights`, the cursor
    /// of each window that shows it on the row `row`, in view.
    pub fn set_previews(
        &mut self,
        id: BufferId,
        of: impl Into<String>,
        (text, highlights): (&str, Highlights),
        row: usize,
    ) {
        if !self.buffer(id).is_some_and(is_previews) {
            return;
        }
        self.previews.label = Some((id, of.into()));
        self.set_internal_text(id, text);
        let _ = self.set_internal_highlights(id, highlights);
        let start = self.buffer(id).map_or(0, |buffer| {
            let text = buffer.text();
            text.line_start(row.min(text.line_count().saturating_sub(1)))
        });
        for window in &mut self.windows {
            if window.buffer() == id {
                window.selections = SelectionSet::new(start);
            }
        }
        self.follow_buffer_windows(id);
    }

    /// The file whose previews `buffer` lists, as its header names it.
    pub(super) fn previews_label(&self, buffer: BufferId) -> Option<&str> {
        (self.previews.label.as_ref())
            .filter(|(id, _)| *id == buffer)
            .map(|(_, label)| label.as_str())
    }

    /// Goes to `offset`, where a preview starts, in the current buffer, with one cursor, and
    /// sets the mark where the cursor was, as `imenu` does.
    pub fn go_to_preview(&mut self, offset: usize) {
        let offset = offset.min(self.current().1.text().len());
        self.go_to_keeping_mark(offset);
    }
}

/// Whether `buffer` lists previews.
pub(super) fn is_previews(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::Previews
}

#[cfg(test)]
mod tests;
