//! Where a file the agent channel's `open` brings for a hosted session whose space is away goes
//! in that space's tree, put in the frame for a visit ([`super::visit`]): beside the session
//! (ADR 0292).
//!
//! Must not depend on: `app`, `dispatch` or `config`; it acts on the editor through oso-core's
//! windows alone, and is told which buffers are sessions'.
//!
//! - **Where:** the tree's window that already shows it; else the selected window, if it shows
//!   no session; else the first window in the tree's order that shows none; else the selected
//!   window splits side by side, the session staying at the left and the file at the right.
//!   Where it cannot split, the file takes the selected window.
//! - **The session a switch shows first:** if no window shows the session a switch to the space
//!   shows (ADR 0254), the selected window shows it before the file is placed, as the switch
//!   would, so that the switch finds it shown, selects its window, and leaves the file in view.
//! - **Selected:** the file's window becomes the tree's selected one, so that what the agent
//!   runs next in the space acts on it.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::Way;
use oso_core::window::WindowId;

/// Shows `buffer` in the frame's tree beside its session, as the module says, and selects its
/// window, which it returns. `lead` is the session a switch to the space shows (ADR 0254): if
/// no window of the tree shows it, the tree's selected window shows it first, as the switch
/// would, so that the switch finds it shown and leaves the file in view. `is_session` tells a
/// session's buffer.
pub fn show_beside_session(
    editor: &mut Editor,
    buffer: BufferId,
    lead: Option<BufferId>,
    is_session: impl Fn(BufferId) -> bool,
) -> WindowId {
    if let Some(lead) = lead
        && !tree(editor).iter().any(|&(_, shown)| shown == lead)
    {
        editor.show(lead);
    }
    let window = place(editor, buffer, is_session);
    editor.show_in(window, buffer);
    editor.select_window(window);
    window
}

/// The tree's window `buffer` goes to, made by a split if no window is free of a session.
fn place(editor: &mut Editor, buffer: BufferId, is_session: impl Fn(BufferId) -> bool) -> WindowId {
    let tree = tree(editor);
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

/// Selects the tree's window that shows `session`, else the one that shows `lead`, the session a switch to
/// the space shows; if none shows either, the tree's selected window shows it, as the switch would. For a
/// device, which only macOS shows (ADR 0382).
#[cfg(any(test, target_os = "macos"))]
pub fn stand_at_session(editor: &mut Editor, session: Option<BufferId>, lead: Option<BufferId>) {
    let tree = tree(editor);
    let window = [session, lead].into_iter().flatten().find_map(|wanted| {
        let found = tree.iter().find(|(_, shown)| *shown == wanted);
        found.map(|(id, _)| *id)
    });
    if let Some(window) = window {
        editor.select_window(window);
    } else if let Some(shown) = lead.or(session) {
        editor.show(shown);
    }
}

/// Whether a window of the frame's tree shows `buffer`.
#[cfg(any(test, target_os = "macos"))]
pub fn shows(editor: &Editor, buffer: BufferId) -> bool {
    tree(editor).iter().any(|&(_, shown)| shown == buffer)
}

/// The tree's windows, in the tree's order, and the buffer each shows: neither the side
/// window, the browser area's nor a docked one.
fn tree(editor: &Editor) -> Vec<(WindowId, BufferId)> {
    let side = editor.side_window();
    (editor.frame().windows().iter())
        .map(|(id, _)| *id)
        .filter(|&id| Some(id) != side && !editor.in_area(id))
        .filter_map(|id| editor.window_by_id(id))
        .filter(|window| window.docked().is_none())
        .map(|window| (window.id(), window.buffer()))
        .collect()
}

#[cfg(test)]
#[path = "beside_tests.rs"]
pub(super) mod tests;
