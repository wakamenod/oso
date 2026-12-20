//! The floats over the tiled panes and under a prompt's: a server's description at point (ADR
//! 0138), and the float that shows a buffer (ADR 0193), what they show and their panes.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::Screen;
use oso_render::{Pane, PaneImage};

use super::origins::on_grid;
use super::{edges, float, tiled};

/// The rows of the floats over the tiled panes and under a prompt's, kept from frame to frame.
#[derive(Default)]
pub(super) struct Beneath {
    /// A server's description at point, and the cells of its first row, which names the
    /// server and is drawn dim (ADR 0138).
    hover: Screen,
    hover_named: Vec<CellRect>,
    /// A float that shows a buffer (ADR 0193).
    pub(super) buffer_float: Screen,
    /// What it draws behind and over its text while it shows the floating terminal's copy
    /// (ADR 0268).
    pub(super) copy_float: tiled::WindowCells,
    /// The pictures of its lines, from its first, which the host gives: the open web pages'
    /// icons (ADR 0206). Empty for a float with none.
    pub(super) icons: Vec<Option<PaneImage>>,
    /// The bytes of the option boxes it draws as images, while it shows an agent's questions
    /// (ADR 0310, as amended).
    pub(super) boxes: Vec<usize>,
    /// Whether its list has no row to put a bar on, which the host gives (ADR 0243).
    pub(super) no_row: bool,
}

impl Beneath {
    /// Takes in what the floats show: the description at point and its first row, and the buffer
    /// float's rows.
    pub(super) fn fill(&mut self, editor: &Editor) {
        editor.hover_screen(&mut self.hover);
        editor.buffer_float_screen(&mut self.buffer_float);
        self.hover_named.clear();
        let named = editor.hover().filter(|shown| shown.top() == 0);
        if let (Some(regions), Some(shown)) = (editor.hover_layout(), named) {
            self.hover_named.push(CellRect {
                rows: 1,
                columns: shown.label().min(regions.inner.columns),
                ..regions.inner
            });
        }
    }
}

/// The floats over the tiled panes and under a prompt's, into `list`: a description at point,
/// which a prompt closes anyway, and a buffer float, which a prompt or a menu, `menu_shown`,
/// hides (ADR 0138, ADR 0193), the floating terminal's with its grid from `drawn` (ADR 0202),
/// and a list's icons beside its lines (ADR 0206).
pub(super) fn panes<'a>(
    editor: &'a Editor,
    beneath: &'a Beneath,
    (drawn, copy_float): (&tiled::Drawn<'a>, float::CopyDrawn<'a>),
    (menu_shown, edges): (bool, Option<&'a edges::Edges<'a>>),
    list: &mut Vec<Pane<'a>>,
) {
    on_grid(list, editor.selected_origin(), |list| {
        float::hover_panes(editor, (&beneath.hover, &beneath.hover_named), list);
    });
    let frame = edges::Edges::frame(edges, false);
    let shown = (
        &beneath.buffer_float,
        &drawn.terminals,
        (menu_shown, beneath.no_row, frame),
    );
    on_grid(
        list,
        editor.float_origin(editor.buffer_float_family()),
        |list| {
            let drawn = (&beneath.icons[..], &beneath.boxes[..], copy_float);
            float::buffer_float_panes(editor, shown, drawn, list);
        },
    );
}
