//! The theme a frame draws in (ADR 0089, ADR 0291), and the window's dark or light look with it
//! (ADR 0329).
//!
//! Must not depend on: key presses or commands; it reads which theme the editor names.

use oso_core::editor::Editor;

use super::View;
use crate::app::{shown_theme::is_dark, terminals};

/// Draws in the theme the editor names, from this frame on: the one chosen, or the one
/// `load-theme`'s prompt selects (ADR 0291). A switch costs this frame only: nothing is shaped
/// again (ADR 0089), and moving through the prompt's list switches at most once a frame. The
/// editor's names are the renderer's, so it never refuses one. The app looks dark or light with
/// it, so that the pages shown follow (ADR 0329).
pub(super) fn take(view: &mut View, editor: &Editor, terminals: &terminals::Host) {
    let wanted = editor.drawn_theme_name();
    let Some(name) = wanted.filter(|_| wanted != view.theme) else {
        return;
    };
    match view.render_state.set_theme(name) {
        Some(_) => {
            view.theme = Some(name);
            view.dark = is_dark(editor);
            view.window.set_dark(view.dark);
        }
        None => debug_assert!(false, "the renderer has no theme named {name}"),
    }
    terminals::retheme(&terminals.map, &terminals.palettes, editor.drawn_theme());
}
