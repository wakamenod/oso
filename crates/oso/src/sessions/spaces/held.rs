//! A file the agent channel's `open` brought for a hosted session whose space was away
//! (ADR 0292): the space holds it, and once the space is next in front, by whatever way in, it
//! shows beside the session, at its line.
//!
//! Must not depend on: `app`, `dispatch` or `config`; it acts on the editor through oso-core's
//! windows alone, and is told which buffers are sessions'.
//!
//! - **One at a time:** the space holds the file opened last; those before stay open buffers,
//!   as several `find-file`s leave them.
//! - **Its last file too:** a space never entered shows it beside its last session on its
//!   first entry, as it shows its last file (ADR 0121).
//! - **Where:** the tree's window that already shows it; else the selected window, if it shows
//!   no session; else the first window in the tree's order that shows none; else the selected
//!   window splits side by side, the session staying at the left, selected, and the file at
//!   the right. Where it cannot split, the file takes the selected window.
//! - **Not under a prompt:** while one is open, the file waits.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::Way;
use oso_core::window::WindowId;

use super::Spaces;

/// A file a space holds for its next time in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Held {
    buffer: BufferId,
    line: Option<usize>,
}

/// Where a held file was shown: its window, and the line to go to there, if one was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShownHeld {
    pub window: WindowId,
    pub buffer: BufferId,
    pub line: Option<usize>,
}

impl Spaces {
    /// Holds `buffer`, at `line`, for space `at` until it is next in front, in place of any it
    /// held; it is also the space's last file.
    pub fn hold_file(&mut self, at: usize, buffer: BufferId, line: Option<usize>) {
        if let Some(space) = self.spaces.get_mut(at) {
            space.held = Some(Held { buffer, line });
            space.last_file = Some(buffer);
        }
    }

    /// Shows the file the space in front holds, if it holds one that is still there and no
    /// prompt is open, as the module says. `is_session` tells a session's buffer.
    pub fn show_held(
        &mut self,
        editor: &mut Editor,
        is_session: impl Fn(BufferId) -> bool,
    ) -> Option<ShownHeld> {
        if editor.prompt().is_some() {
            return None;
        }
        let space = self.spaces.get_mut(self.current?)?;
        let held = space.held.take()?;
        editor.buffer(held.buffer)?;
        let window = place(editor, held.buffer, is_session);
        editor.show_in(window, held.buffer);
        Some(ShownHeld {
            window,
            buffer: held.buffer,
            line: held.line,
        })
    }
}

/// The tree's window `buffer` goes to, made by a split if no window is free of a session.
fn place(editor: &mut Editor, buffer: BufferId, is_session: impl Fn(BufferId) -> bool) -> WindowId {
    let side = editor.side_window();
    let tree: Vec<(WindowId, BufferId)> = (editor.frame().windows().iter())
        .map(|(id, _)| *id)
        .filter(|&id| Some(id) != side && !editor.in_area(id))
        .filter_map(|id| editor.window_by_id(id))
        .filter(|window| window.docked().is_none())
        .map(|window| (window.id(), window.buffer()))
        .collect();
    let selected = editor.tree_window();
    if let Some(&(id, _)) = tree.iter().find(|(_, shown)| *shown == buffer) {
        return id;
    }
    let free = |&(id, shown): &(WindowId, BufferId)| (!is_session(shown)).then_some(id);
    let selected_free = (tree.iter()).find(|(id, _)| *id == selected).and_then(free);
    if let Some(id) = selected_free.or_else(|| tree.iter().find_map(free)) {
        return id;
    }
    editor.split_window(Way::Across, false).unwrap_or(selected)
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
