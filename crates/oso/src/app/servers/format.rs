//! A buffer's formatting on the UI thread (ADR 0192, step 5, as `eglot-format-buffer`): the
//! buffer's server, or the one that stands beside it (ADR 0347, step 6), is asked to format it with the buffer's indentation, and its answer applies
//! whole or not at all. The person's saves that format first are `on_save` (ADR 0343).
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.
//!
//! - Only the person formats (Q13): `lsp-format-buffer` is `Person`, with no key.
//! - The ask sends `tabSize` and `insertSpaces` from the buffer's indentation: a level's columns
//!   of spaces, or a tab's width with tabs.
//! - It waits 30 s (`FORMAT_WAIT`); `C-g` stops it, and the server is told, as it is when a
//!   newer `lsp-format-buffer` drops it. One format at a time, and an answer or a failure counts
//!   only if it is the format's own: its server, its buffer and its ask's serial. One for a
//!   buffer killed meanwhile is dropped unsaid.
//! - The answer applies only to the buffer at the revision asked about, as one change for undo,
//!   every cursor and mark mapped through it (`Editor::apply_server_edit`), and the buffer is
//!   left unsaved. A buffer changed since is not touched: [`CHANGED`].

use std::path::PathBuf;

use oso_core::buffer::BufferId;
use oso_core::editor::{AskAt, BufferEdit};
use oso_core::indent::Style;
use oso_lsp::server::{Answered, AskContext, AskFailure, AskKind, OpenEdit};

use super::super::App;
use super::asks::{Asker, Who};

mod on_save;

pub(super) use on_save::SaveFormats;

/// What the echo area says of a format whose buffer changed while the server answered.
pub(super) const CHANGED: &str = "Buffer changed while formatting; format again";

/// The format under way: its server, by its root and entry, the buffer asked about, at which
/// revision, and its ask's serial.
#[derive(Debug)]
pub(super) struct Formatting {
    server: (PathBuf, String),
    buffer: BufferId,
    revision: u64,
    serial: u64,
}

/// The indentation a format is asked with: a level's columns of spaces, or a tab's width with
/// tabs, as Eglot sends `tab-width` and `indent-tabs-mode`.
pub(super) fn options_of(settings: oso_core::indent::Settings) -> AskContext {
    let (columns, spaces) = match settings.style() {
        Style::Spaces => (settings.indent_size(), true),
        Style::Tabs => (settings.tab_width().get() as usize, false),
    };
    AskContext::Format {
        tab_size: u32::try_from(columns).unwrap_or(u32::MAX),
        spaces,
    }
}

impl App {
    /// `lsp-format-buffer`: asks the server that formats `buffer` to, or says why not. A
    /// format under way goes.
    pub(super) fn lsp_format(&mut self, buffer: BufferId) {
        self.drop_format(None);
        let Some(shown) = self.editor.buffer(buffer) else {
            return;
        };
        if self.servers.save_formats.waits_for(buffer) {
            self.editor
                .message("The buffer is being formatted and saved");
            return;
        }
        if shown.read_only().is_some() {
            self.editor.message("Buffer is read-only");
            return;
        }
        let at = AskAt {
            buffer,
            revision: shown.revision(),
            offset: 0,
            agent: false,
        };
        let context = options_of(shown.indent_settings());
        // Says why not, a buffer that may hold secrets among them.
        let Some(index) = self.formatter_to_ask(buffer) else {
            return;
        };
        let running = &self.servers.running[index];
        let server = (running.root.clone(), running.entry.name.clone());
        self.send_ask(index, (at, AskKind::Format, context), Who::Person);
        self.editor
            .message(format!("{} formats\u{2026} (C-g stops)", server.1));
        self.servers.format = Some(Formatting {
            server,
            buffer,
            revision: at.revision,
            serial: self.servers.serial,
        });
        self.sync_format_waits();
    }

    /// Takes the format under way if `taken`, server `index`'s answer, is its own.
    fn take_format(
        &mut self,
        index: usize,
        taken: Option<&(BufferId, Asker)>,
    ) -> Option<Formatting> {
        let format = self.servers.format.as_ref()?;
        let owns = self.servers.find(&format.server.0, &format.server.1) == Some(index)
            && taken.is_some_and(|(asked, asker)| {
                *asked == format.buffer && asker.serial() == format.serial
            });
        owns.then(|| self.servers.format.take()).flatten()
    }

    /// What the server answered to a format, for who asked, `taken`: its edit or its failure
    /// goes to the save or the format it is the answer of, wherever the person is now.
    pub(super) fn format_answered(
        &mut self,
        index: usize,
        taken: Option<(BufferId, Asker)>,
        outcome: Result<Answered, AskFailure>,
    ) {
        let Some(outcome) = self.save_format_answered(index, taken.as_ref(), outcome) else {
            return;
        };
        match outcome {
            Ok(Answered::NotFormatted) => self.not_formatted(index, taken),
            Ok(Answered::Formatted(edit)) => self.formatted(index, taken, edit),
            Ok(other) => self.freer.free(other),
            Err(why) => self.format_failed(index, taken, &why),
        }
        self.sync_format_waits();
    }

    /// Tells the dispatcher whether a format or a save's waits, which `C-g` then stops.
    fn sync_format_waits(&mut self) {
        let waits = self.servers.format.is_some() || self.servers.save_formats.wait();
        self.dispatcher.set_format_waits(waits);
    }

    /// The server gave no formatting, for who asked, `taken`.
    fn not_formatted(&mut self, index: usize, taken: Option<(BufferId, Asker)>) {
        if let Some(format) = self.take_format(index, taken.as_ref())
            && self.editor.buffer(format.buffer).is_some()
        {
            let name = format.server.1;
            self.editor.message(format!("{name}: already formatted"));
            self.request_redraw();
        }
    }

    /// The server's formatting came for who asked, `taken`: it applies if the buffer is still
    /// at the revision asked about.
    fn formatted(&mut self, index: usize, taken: Option<(BufferId, Asker)>, edit: OpenEdit) {
        let Some(format) = self.take_format(index, taken.as_ref()) else {
            return self.freer.free(edit);
        };
        let name = format.server.1;
        // A buffer killed meanwhile is not told of.
        if self.editor.buffer(format.buffer).is_none() {
            return self.freer.free(edit);
        }
        let unchanged = self
            .editor
            .buffer(format.buffer)
            .map(|shown| shown.revision())
            == Some(format.revision)
            && (edit.document, edit.revision) == (format.buffer.get(), format.revision);
        if !unchanged {
            self.freer.free(edit);
            self.editor.message(CHANGED);
            return self.request_redraw();
        }
        if edit.edits.is_empty() {
            self.editor.message(format!("{name}: already formatted"));
            return self.request_redraw();
        }
        let part = BufferEdit {
            buffer: format.buffer,
            revision: format.revision,
            edits: edit.edits,
        };
        let said = match self.editor.apply_server_edit(vec![part]) {
            Ok(applied) => {
                let edits = if applied.edits == 1 { "edit" } else { "edits" };
                // As Eglot leaves it.
                format!(
                    "{name} formatted the buffer: {} {edits}, unsaved; C-x C-s saves",
                    applied.edits
                )
            }
            Err(why) => format!("{name}: not formatted: {why}"),
        };
        self.editor.message(said);
        self.request_redraw();
    }

    /// The server's formatting failed: if it is the format's own ask, the format ends, and the
    /// echo area says why, or that the buffer changed meanwhile.
    fn format_failed(&mut self, index: usize, taken: Option<(BufferId, Asker)>, why: &AskFailure) {
        let Some(format) = self.take_format(index, taken.as_ref()) else {
            return;
        };
        let name = &format.server.1;
        // A buffer killed meanwhile is not told of.
        if self.editor.buffer(format.buffer).is_none() {
            return;
        }
        let changed = self
            .editor
            .buffer(format.buffer)
            .map(|shown| shown.revision())
            != Some(format.revision);
        let said = match why {
            _ if changed => CHANGED.to_owned(),
            why => failure(name, why),
        };
        // The server's text may quote what it read: shown, not logged.
        self.editor.message_unlogged(said);
        self.request_redraw();
    }

    /// `C-g` while a format waits: it stops, and the server is told; a save that waits for one
    /// goes on without it.
    pub(super) fn cancel_format(&mut self) {
        self.drop_format(Some("stopped"));
        self.end_save_formats();
        self.request_redraw();
    }

    /// Drops the format under way, saying `said` of it if given: its ask is cancelled and the
    /// server told.
    fn drop_format(&mut self, said: Option<&str>) {
        let Some(format) = self.servers.format.take() else {
            return;
        };
        self.sync_format_waits();
        self.cancel_format_ask(&format.server, format.buffer);
        if let Some(said) = said {
            self.editor
                .message(format!("{}: format {said}", format.server.1));
        }
    }

    /// Cancels `server`'s ask to format `buffer`, and tells it.
    fn cancel_format_ask(&mut self, server: &(PathBuf, String), buffer: BufferId) {
        if let Some(index) = self.servers.find(&server.0, &server.1) {
            let running = &mut self.servers.running[index];
            running.server.cancel(buffer.get(), AskKind::Format);
            running.asked.remove(&(buffer, AskKind::Format));
        }
    }
}

/// Why `name` did not format, from its failure.
fn failure(name: &str, why: &AskFailure) -> String {
    match why {
        AskFailure::Other(why) if why.starts_with("it does not format") => {
            why.replacen("it", name, 1)
        }
        why => super::places::failed(name, AskKind::Format, why),
    }
}

#[cfg(test)]
mod tests;
