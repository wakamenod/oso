//! Copy mode in the app (ADR 0203), as ghostel's: `C-c C-t` asks the selected terminal's thread
//! for its screen and scrollback as text, `oso-terminal-copy` builds that into a buffer's text,
//! and the copy, `NAME (copy)`, read-only, is shown in the terminal's window, at the line the
//! view showed and the cursor's place. Leaving it shows the terminal again at its bottom, drops
//! the copy off the UI thread, and sends the key that left, if one did. Its program keeps
//! running meanwhile. The copy follows its terminal for the agent channel: withheld unless the
//! person let agents read the terminal, and while its program reads a password.
//!
//! Must not depend on: how a frame is drawn. Nothing here logs the text.

use std::collections::HashMap;

use oso_core::buffer::{BufferId, Mode};
use oso_core::display_map::TabWidth;
use oso_core::editor::Editor;
use oso_core::key::KeyPress;
use oso_core::load::{Reloaded, decode_all};
use oso_core::rope::Rope;
use oso_core::selection::SelectionSet;
use oso_core::window::{Scroll, WindowId};
use oso_term::{Copied, Place};

use super::super::{App, UserEvent};

/// What the echo area says on entering a copy.
const ENTERED: &str =
    "Copy mode: q or a typed key goes back to the terminal; M-w copies the region";

/// The terminals in copy mode, by their buffers, and the asks made.
#[derive(Default)]
pub(in crate::app) struct Copies {
    /// The last ask's number; each ask has a new one.
    asked: u64,
    by_terminal: HashMap<BufferId, Copying>,
}

/// One terminal's copy, from the ask on.
struct Copying {
    ask: u64,
    /// The window it was asked in, which shows the copy once it is built.
    window: WindowId,
    /// The copy's buffer, once it shows.
    buffer: Option<BufferId>,
}

/// A copy built off the UI thread.
pub(crate) struct Built {
    terminal: BufferId,
    ask: u64,
    text: Reloaded,
    /// Where the view's first row starts and where point goes, as offsets in the text.
    top: usize,
    point: usize,
    /// The scrollback's rows left out to keep within the bound.
    cut: usize,
}

/// Its text is the terminal's, which no log line holds.
impl std::fmt::Debug for Built {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Built")
            .field("terminal", &self.terminal)
            .field("ask", &self.ask)
            .finish_non_exhaustive()
    }
}

impl App {
    /// `C-c C-t` in a terminal: asks its thread for the screen and the scrollback.
    pub(super) fn copy_asked(&mut self) {
        if self.float_shown().is_some() {
            self.editor
                .message("Copy mode comes to the floating terminal later; use a window");
            return;
        }
        let window = self.editor.tiled().0;
        let (window, terminal) = (window.id(), window.buffer());
        let Some(hosted) = self.terminals.map.get(terminal) else {
            return;
        };
        let Some(handle) = &hosted.terminal else {
            self.editor
                .message("No program runs in this terminal: nothing to copy");
            return;
        };
        let copies = &mut self.terminals.copies;
        if copies.by_terminal.contains_key(&terminal) {
            return;
        }
        copies.asked += 1;
        let ask = copies.asked;
        handle.read_copy(ask);
        copies.by_terminal.insert(
            terminal,
            Copying {
                ask,
                window,
                buffer: None,
            },
        );
    }

    /// The terminal `terminal`'s thread read its screen and scrollback for the copy asked:
    /// the text is built into a buffer's off the UI thread. A read no ask waits for any more
    /// goes.
    pub(super) fn copy_read(&mut self, terminal: BufferId, copied: Copied) {
        let waits = (self.terminals.copies.by_terminal.get(&terminal))
            .is_some_and(|copying| copying.ask == copied.ask && copying.buffer.is_none());
        if !waits {
            return self.freer.free(copied);
        }
        // The rows the view shows: the cursor is shown with them, or point goes to the top.
        let rows = (self.terminals.map.get(terminal))
            .and_then(|hosted| hosted.sized)
            .map_or(0, |size| usize::from(size.rows));
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-terminal-copy".into())
            .spawn(move || {
                let built = build(terminal, copied, rows);
                let _ = waker.send(UserEvent::TerminalCopy(Box::new(built)));
            });
        if spawned.is_err() {
            self.terminals.copies.by_terminal.remove(&terminal);
            self.editor.message("The terminal's copy could not be made");
        }
    }

    /// A copy is built: it shows in the window it was asked in, if that still shows its
    /// terminal; else it goes.
    pub(in crate::app) fn copy_built(&mut self, built: Built) {
        let Built {
            terminal,
            ask,
            text,
            top,
            point,
            cut,
        } = built;
        let Some(copying) = (self.terminals.copies.by_terminal.get(&terminal))
            .filter(|copying| copying.ask == ask && copying.buffer.is_none())
        else {
            return self.freer.free(text);
        };
        let window = copying.window;
        let shows = (self.editor.window_by_id(window)).is_some_and(|w| w.buffer() == terminal);
        let name = self
            .editor
            .buffer(terminal)
            .map(|b| format!("{} (copy)", b.name()));
        let (true, Some(name)) = (shows, name) else {
            self.terminals.copies.by_terminal.remove(&terminal);
            return self.freer.free(text);
        };
        let copy = self.editor.add_internal_buffer(name, Mode::TerminalCopy);
        follow_terminal_for_agents(&mut self.editor, terminal, copy);
        self.editor.set_wraps(copy, true);
        let left = self.editor.set_internal_reloaded(copy, text);
        self.freer.free(left);
        self.editor.show_in(window, copy);
        self.editor.restore_positions_in(
            window,
            SelectionSet::new(point),
            Scroll {
                start: top,
                left: 0,
            },
        );
        if let Some(copying) = self.terminals.copies.by_terminal.get_mut(&terminal) {
            copying.buffer = Some(copy);
        }
        if cut > 0 {
            self.editor.message(format!(
                "{ENTERED}. {cut} rows older than these were left out (64 MiB)"
            ));
        } else {
            self.editor.message(ENTERED);
        }
        self.request_redraw();
    }

    /// `q`, `M-w` or a typed key in a copy: its terminal shows again at its bottom where the
    /// copy showed, the copy goes, and `keys` go to the program.
    pub(super) fn copy_left(&mut self, keys: Vec<KeyPress>) {
        let window = self.editor.tiled().0;
        let (window, copy) = (window.id(), window.buffer());
        let Some(terminal) = (self.terminals.copies.by_terminal.iter())
            .find(|(_, copying)| copying.buffer == Some(copy))
            .map(|(terminal, _)| *terminal)
        else {
            return;
        };
        self.terminals.copies.by_terminal.remove(&terminal);
        if self.editor.buffer(terminal).is_some() {
            self.editor.show_in(window, terminal);
        }
        if let Some(buffer) = self.editor.remove_internal_buffer(copy) {
            self.freer.free(buffer);
        }
        if let Some(handle) = self
            .terminals
            .map
            .get(terminal)
            .and_then(|h| h.terminal.as_ref())
        {
            handle.scroll(oso_term::Scroll::Bottom);
        }
        if !keys.is_empty() && self.editor.buffer(terminal).is_some() {
            self.dispatcher
                .send_keys_to(&mut self.editor, terminal, keys);
            for (buffer, send) in self.dispatcher.take_terminal_sends(&mut self.editor) {
                self.terminal_send(buffer, send);
            }
        }
        self.request_redraw();
    }

    /// After each event: forgets copies whose buffer went, and keeps each copy as readable to
    /// the agent channel as its terminal is.
    pub(super) fn sync_copies(&mut self) {
        let editor = &self.editor;
        (self.terminals.copies.by_terminal).retain(|_, copying| {
            copying
                .buffer
                .is_none_or(|copy| editor.buffer(copy).is_some())
        });
        let shown: Vec<(BufferId, BufferId)> = (self.terminals.copies.by_terminal.iter())
            .filter_map(|(terminal, copying)| Some((*terminal, copying.buffer?)))
            .collect();
        for (terminal, copy) in shown {
            follow_terminal_for_agents(&mut self.editor, terminal, copy);
        }
    }
}

/// Withholds the copy `copy` from the agent channel unless agents may read its terminal and
/// its program reads no password, or when the terminal went.
fn follow_terminal_for_agents(editor: &mut Editor, terminal: BufferId, copy: BufferId) {
    let readable =
        (editor.buffer(terminal)).is_some_and(|buffer| buffer.agent_reads() && !buffer.is_secret());
    if let Some(buffer) = editor.buffer_mut(copy)
        && buffer.withheld_from_agents() == readable
    {
        buffer.set_withheld_from_agents(!readable);
    }
}

/// The copy as a buffer's text, with where its view and point start: point at the cursor
/// while the cursor is among the `rows` the view shows from its top, else at the top.
fn build(terminal: BufferId, copied: Copied, rows: usize) -> Built {
    let Copied {
        ask,
        text,
        view_top,
        cursor,
        cut,
    } = copied;
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let offset = |place: Place| {
        let start = starts.get(place.line).copied().unwrap_or(text.len());
        (start + place.byte).min(text.len())
    };
    let top = offset(view_top);
    let shown = |place: &Place| place.line >= view_top.line && place.line < view_top.line + rows;
    let point = cursor.filter(shown).map_or(top, offset);
    let text = decode_all(text.as_bytes(), TabWidth::default()).compared_with(&Rope::new());
    Built {
        terminal,
        ask,
        text,
        top,
        point,
        cut,
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::BufferId;
    use oso_term::{Copied, Place};

    use super::{build, follow_terminal_for_agents};

    fn copied(text: &str, view_top: Place, cursor: Option<Place>) -> Copied {
        Copied {
            ask: 7,
            text: text.to_owned(),
            view_top,
            cursor,
            cut: 0,
        }
    }

    fn id() -> BufferId {
        let mut editor = oso_core::editor::Editor::default();
        editor.add_internal_buffer("t", oso_core::buffer::Mode::Fundamental)
    }

    #[test]
    fn point_is_at_the_cursor_shown_and_else_at_the_views_top() {
        let text = "a\nbb\nccc\n$ x";
        let cursor = Some(Place { line: 3, byte: 2 });
        let built = build(id(), copied(text, Place { line: 1, byte: 0 }, cursor), 3);
        assert_eq!((built.top, built.point, built.ask), (2, 11, 7));
        let scrolled_back = build(id(), copied(text, Place { line: 0, byte: 0 }, cursor), 2);
        assert_eq!((scrolled_back.top, scrolled_back.point), (0, 0));
    }

    #[test]
    fn places_past_the_text_come_back_to_its_end() {
        let built = build(id(), copied("ab", Place { line: 4, byte: 9 }, None), 1);
        assert_eq!((built.top, built.point), (2, 2));
    }

    /// The copy follows its terminal for the agent channel: readable only while the person lets
    /// agents read the terminal and its program reads no password, and withheld once it goes.
    #[test]
    fn a_copy_follows_its_terminals_leave_to_read_and_its_password_prompt() {
        let mut editor = oso_core::editor::Editor::default();
        let terminal = editor.add_terminal_buffer("*terminal*");
        let copy =
            editor.add_internal_buffer("*terminal* (copy)", oso_core::buffer::Mode::TerminalCopy);
        let withheld =
            |editor: &oso_core::editor::Editor| editor.buffer(copy).unwrap().withheld_from_agents();
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(withheld(&editor), "agents may not read the terminal");
        editor.set_agent_reads(terminal, true);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(!withheld(&editor), "allowed");
        editor.set_echo_off(terminal, true);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(withheld(&editor), "its program reads a password");
        editor.set_echo_off(terminal, false);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(!withheld(&editor), "the prompt is over");
        editor.set_agent_reads(terminal, false);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(withheld(&editor), "taken back");
        editor.set_agent_reads(terminal, true);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        editor.kill_buffer(terminal);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(withheld(&editor), "the terminal went");
    }
}
