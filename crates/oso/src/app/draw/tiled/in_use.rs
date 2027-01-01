//! Which tiled windows are not in use, and dimmed (ADR 0298): every one but the window keys go
//! to, or the one beneath the prompts and a buffer float, with the other windows of its card,
//! a dock and its host (ADR 0170). With one window, or `[ui] inactive_dim = 0`, none is.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - A window's text, gutter, sign column, placeholder, footer, what its composer says and modeline
//!   are dimmed; its
//!   divider and a dock's rules draw no glyph, and a page's line is a page's, which is never
//!   dimmed.

use oso_core::editor::Editor;
use oso_core::window::{Window, WindowId};
use oso_render::Pane;

use super::ids::{Part, pane_id};

/// The parts of a window a window not in use dims.
const DIMMED: [Part; 14] = [
    Part::Text,
    Part::Gutter,
    Part::Modeline,
    Part::Signs,
    Part::Placeholder,
    Part::Footer,
    Part::Model,
    Part::Said,
    Part::Attached,
    Part::Names,
    Part::NamesNumber,
    Part::Field,
    Part::FieldLeft,
    Part::FieldRight,
];

/// Dims `dim` of the way the panes of `panes` of each tiled window not in use.
pub(in crate::app::draw) fn dim_not_in_use(editor: &Editor, dim: f32, panes: &mut [Pane<'_>]) {
    if dim <= 0.0 {
        return;
    }
    let windows = editor.frame().windows();
    let undocked = (windows.iter())
        .filter(|(id, _)| (editor.window_by_id(*id)).is_some_and(|w| w.docked().is_none()))
        .count();
    if undocked < 2 {
        return;
    }
    let in_use = editor.tiled().0;
    for (id, _) in windows {
        if is_in_use(editor, in_use, *id) {
            continue;
        }
        for part in DIMMED {
            let pane = pane_id(*id, part);
            (panes.iter_mut())
                .filter(|p| p.id == pane)
                .for_each(|p| p.dim = dim);
        }
    }
}

/// Whether the window `id` is `in_use`, the window keys go to or the one beneath the prompts,
/// or one of the windows of its card: a dock and its host (ADR 0170).
pub(in crate::app::draw) fn is_in_use(editor: &Editor, in_use: &Window, id: WindowId) -> bool {
    if id == in_use.id() {
        return true;
    }
    let Some(window) = editor.window_by_id(id) else {
        return false;
    };
    // A docked window's card is its host buffer's, a host's its own buffer's.
    let card = |w: &Window| w.docked().map_or(w.buffer(), |(host, _)| host);
    (window.docked().is_some() || in_use.docked().is_some()) && card(window) == card(in_use)
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;
    use oso_core::frame::{CellRect, FrameSize, Way};
    use oso_core::minibuffer::Kind;
    use oso_core::window::WindowId;
    use oso_render::{Bands, Layer, Lift, Pane, PaneContent, PaneRows, Rules};

    use super::super::ids::{Part, pane_id};
    use super::dim_not_in_use;

    /// An editor of two windows side by side, the left selected.
    fn two_windows() -> (Editor, WindowId, WindowId) {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 160,
        });
        let left = editor.window().id();
        let right = editor.split_window(Way::Across, false).unwrap();
        (editor, left, right)
    }

    /// A pane of no content as the `part` of `window` would be.
    fn part(window: WindowId, part: Part) -> Pane<'static> {
        Pane {
            id: pane_id(window, part),
            region: CellRect {
                row: 0,
                column: 0,
                rows: 0,
                columns: 0,
            },
            layer: Layer::TILED,
            origin: None,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(&[]),
            dim: 0.0,
            lift: Lift::NONE,
        }
    }

    /// The dim of `windows`' text, modeline and divider panes, after dimming by 0.12.
    fn dims(editor: &Editor, windows: &[WindowId]) -> Vec<[f32; 3]> {
        let parts = [Part::Text, Part::Modeline, Part::Divider];
        let mut panes: Vec<Pane<'_>> = (windows.iter())
            .flat_map(|&w| parts.map(|p| part(w, p)))
            .collect();
        dim_not_in_use(editor, 0.12, &mut panes);
        panes
            .chunks(3)
            .map(|c| [c[0].dim, c[1].dim, c[2].dim])
            .collect()
    }

    #[test]
    fn every_window_but_the_selected_one_is_dimmed_and_not_its_divider() {
        let (mut editor, left, right) = two_windows();
        assert_eq!(dims(&editor, &[left, right]), [[0.0; 3], [0.12, 0.12, 0.0]]);
        editor.select_window(right);
        assert_eq!(dims(&editor, &[left, right]), [[0.12, 0.12, 0.0], [0.0; 3]]);
    }

    #[test]
    fn one_window_or_no_dim_dims_nothing() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        let only = editor.window().id();
        assert_eq!(dims(&editor, &[only]), [[0.0; 3]]);
        let (editor, left, right) = two_windows();
        let mut panes = vec![part(left, Part::Text), part(right, Part::Text)];
        dim_not_in_use(&editor, 0.0, &mut panes);
        assert!(panes.iter().all(|p| p.dim == 0.0));
    }

    #[test]
    fn the_window_a_prompt_came_from_stays_in_use() {
        let (mut editor, left, right) = two_windows();
        editor
            .open_prompt("Ask: ", Kind::Text { history: None })
            .unwrap();
        assert_eq!(dims(&editor, &[left, right]), [[0.0; 3], [0.12, 0.12, 0.0]]);
    }
}
