//! A file the agent channel's `open` brought for a hosted session whose space is away
//! (ADR 0292): the space holds it, the echo area says so in one line, and once the space is in
//! front it shows beside the session, at its line ([`crate::sessions::spaces::ShownHeld`]).
//!
//! Must not depend on: sockets, threads or the loader; the file is loaded and judged before it
//! comes here.
//!
//! - **The front stays:** no window, selection, point or layout of the space in front changes.
//! - **What the person sees:** "Opened NAME in space SPACE" in the echo area, the buffer's name
//!   only, and a line in `*Agent*`.
//! - **What the agent hears:** the buffer, its name and space, and that it is not shown yet.

use serde_json::json;

use oso_core::buffer::BufferId;
use oso_core::command::Reach;

use super::super::App;
use crate::channel::Reply;
use crate::dispatch::Given;

/// The most characters of a buffer's or a space's name the echo area and the reply say.
const MOST_NAMED: usize = 80;

/// What the agent hears of a file its space holds.
const HELD: &str = "your session's space is not in front: the file opened there, and shows \
                    beside your session once the person goes to that space";

impl App {
    /// Holds `buffer`, a file the channel opened and judged, for space `at`, which is away,
    /// and replies.
    pub(super) fn hold_for_space(
        &mut self,
        at: usize,
        buffer: BufferId,
        line: Option<usize>,
    ) -> Reply {
        self.watch.spaces_mut().hold_file(at, buffer, line);
        let name = (self.editor.buffer(buffer)).map(|b| b.name().to_owned());
        let shown_name = crate::git::printable(name.as_deref().unwrap_or(""), MOST_NAMED);
        let space = crate::git::printable(&self.space_label(at), MOST_NAMED);
        self.editor
            .message(format!("Opened {shown_name} in space {space}"));
        self.agent_log(&format!("open {shown_name}: ok, held in space {space}"));
        // What opening it would have started waits for the person, as for a file shown
        // (ADR 0118, Q6).
        self.starting.ask();
        self.settle_opens();
        self.request_redraw();
        let mut reply = json!({
            "buffer": buffer.get(),
            "name": name,
            "space": space,
            "shown": false,
            "note": HELD,
        });
        if let Some(note) = self.waits_note(buffer, false) {
            reply["waits"] = json!(note);
        }
        Ok(reply)
    }

    /// Shows the file the space in front holds, if it holds one and no prompt is open: beside
    /// its session, at its line, the window selected staying selected. After every event, so
    /// that whatever brought the space in front, and what it showed then (ADR 0254), comes
    /// first.
    pub(super) fn show_held_file(&mut self) {
        let table = self.hosting.table();
        let is_session = |id: BufferId| table.by_buffer(id).is_some();
        let Some(shown) = self
            .watch
            .spaces_mut()
            .show_held(&mut self.editor, is_session)
        else {
            return;
        };
        if let Some(line) = shown.line {
            let selected = self.editor.tiled().0.id();
            self.editor.select_window(shown.window);
            let line = isize::try_from(line).unwrap_or(isize::MAX);
            let _ = self.dispatcher.run_for_agent(
                &mut self.editor,
                "goto-line",
                Given::Count(line),
                Reach::Look,
            );
            self.editor.select_window(selected);
        }
        let name = (self.editor.buffer(shown.buffer)).map_or("", |b| b.name());
        let name = crate::git::printable(name, MOST_NAMED);
        self.agent_log(&format!("open {name}: shown, its space in front"));
        self.request_redraw();
    }
}
