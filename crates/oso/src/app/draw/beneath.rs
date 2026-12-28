//! The floats over the tiled panes and under a prompt's: a server's description at point (ADR
//! 0138), and the float that shows a buffer (ADR 0193), what they show and their panes.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use std::fmt::Write as _;
use std::ops::Range;

use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::Screen;
use oso_render::{Face, Pane, PaneImage};

use super::origins::on_grid;
use super::{edges, float, tiled};
use crate::app::sessions::NativeSessions;

/// The rows of the floats over the tiled panes and under a prompt's, kept from frame to frame.
#[derive(Default)]
pub(super) struct Beneath {
    /// A server's description at point, and the cells of its first row, which names the
    /// server and is drawn dim (ADR 0138).
    hover: Screen,
    hover_named: Vec<CellRect>,
    /// Where its fences' code is in its buffer, which the host gives, and the cells of the band
    /// behind those lines (ADR 0351).
    pub(super) hover_code: Vec<Range<usize>>,
    hover_band: Vec<CellRect>,
    /// A float that shows a buffer (ADR 0193).
    pub(super) buffer_float: Screen,
    /// What it draws behind and over its text while it shows the floating terminal's copy
    /// (ADR 0268).
    pub(super) copy_float: tiled::WindowCells,
    /// The pictures of its lines, from its first, which the host gives: the open web pages'
    /// icons (ADR 0206). Empty for a float with none.
    pub(super) icons: Vec<Option<PaneImage>>,
    /// How many rows a narrowed list has, for its keys' row's right, which the host gives (ADR
    /// 0253); else empty.
    pub(super) list_count: String,
    /// Whether a narrowed list has no row, so none to mark.
    pub(super) list_empty: bool,
    /// The bytes of the option boxes and of the arrow before the chosen one it draws as images,
    /// while it shows an agent's questions (ADR 0310, as amended; ADR 0353).
    pub(super) boxes: Vec<usize>,
    /// What it draws beside its text while it shows a call's questions (ADR 0353).
    pub(super) asked: Asked,
    /// Whether its list has no row to put a bar on, which the host gives (ADR 0243).
    pub(super) no_row: bool,
}

/// What a call's questions' float draws beside its text (ADR 0353).
#[derive(Debug, Default)]
pub(super) struct Asked {
    /// Its first row's words, which do not scroll; empty for another float.
    pub(super) title: String,
    /// The rows of its text the mark's spot takes, behind which is a list's selected colour.
    pub(super) marked: Range<usize>,
    /// What the right of its keys' row says, `1 of 2 answered`, empty for one question, or a
    /// narrowed list's `8 of 36 rows`.
    pub(super) count: String,
    /// Every question was read and has an answer: the key that sends them is on a chip.
    pub(super) ready: bool,
}

impl Asked {
    /// Takes in what the buffer float says of a call's questions, if it shows some of `natives`'.
    pub(super) fn fill(&mut self, editor: &Editor, natives: Option<&NativeSessions>) {
        self.title.clear();
        self.count.clear();
        (self.marked, self.ready) = (0..0, false);
        let look = natives
            .filter(|_| editor.buffer_float_layout().is_some())
            .and_then(|natives| natives.questions_look(editor.window().buffer()));
        if let Some((title, marked, (answered, asked, ready))) = look {
            self.title.push_str(title);
            (self.marked, self.ready) = (marked, ready);
            if asked > 1 {
                let _ = write!(self.count, "{answered} of {asked} answered");
            }
        }
    }
}

impl Beneath {
    /// Takes in what the floats show: the description at point and its first row, and the buffer
    /// float's rows.
    pub(super) fn fill(&mut self, editor: &Editor) {
        editor.hover_screen(&mut self.hover);
        editor.buffer_float_screen(&mut self.buffer_float);
        self.hover_named.clear();
        self.hover_band.clear();
        if let Some(regions) = editor.hover_layout() {
            band(
                &self.hover,
                regions.inner,
                &self.hover_code,
                &mut self.hover_band,
            );
        }
        let named = editor.hover().filter(|shown| shown.top() == 0);
        if let (Some(regions), Some(shown)) = (editor.hover_layout(), named) {
            self.hover_named.push(CellRect {
                rows: 1,
                columns: shown.label().min(regions.inner.columns),
                ..regions.inner
            });
        }
    }

    /// What the buffer float says beside its text: of a call's questions, if it shows some of
    /// `natives`', or how many rows a narrowed list has.
    pub(super) fn say_beside(&mut self, editor: &Editor, natives: Option<&NativeSessions>) {
        self.asked.fill(editor, natives);
        if !self.list_count.is_empty() {
            self.asked.count.clone_from(&self.list_count);
        }
    }

    /// What is behind the description's text: its code's band, the background's own colour, as
    /// Org's can hardly be told from a float in `light` (ADR 0351, as amended).
    pub(super) fn hover_fills(&self) -> [(Face, &[CellRect]); 1] {
        [(Face::Text, &self.hover_band[..])]
    }
}

/// The cells of the rows of `inner`, as `screen` shows them, whose text is in `code`, into `out`:
/// each block of them one rectangle.
fn band(screen: &Screen, inner: CellRect, code: &[Range<usize>], out: &mut Vec<CellRect>) {
    let mut last = None;
    for (index, row) in screen.in_view(inner.rows).iter().enumerate() {
        let at = code.partition_point(|code| code.end <= row.start);
        let of = (code.get(at).is_some_and(|code| code.start <= row.start)).then_some(at);
        match out.last_mut() {
            Some(band) if of.is_some() && of == last => band.rows += 1,
            _ if of.is_some() => out.push(CellRect {
                row: inner.row + index,
                rows: 1,
                ..inner
            }),
            _ => {}
        }
        last = of;
    }
}

/// The floats over the tiled panes and under a prompt's, into `list`: a description at point,
/// which a prompt closes anyway, and a buffer float, which a prompt or a menu, `menu_shown`,
/// hides (ADR 0138, ADR 0193), the floating terminal's with its grid from `drawn` (ADR 0202),
/// and a list's icons beside its lines (ADR 0206). Returns where in `list` the buffer float's
/// panes start.
pub(super) fn panes<'a>(
    editor: &'a Editor,
    (beneath, hover_fills): (&'a Beneath, &'a [(Face, &'a [CellRect])]),
    (drawn, copy_float): (&tiled::Drawn<'a>, float::CopyDrawn<'a>),
    (menu_shown, edges): (bool, Option<&'a edges::Edges<'a>>),
    list: &mut Vec<Pane<'a>>,
) -> usize {
    on_grid(list, editor.selected_origin(), |list| {
        let marks = (&beneath.hover_named[..], hover_fills);
        float::hover_panes(editor, (&beneath.hover, marks), list);
    });
    let under = list.len();
    let frame = edges::Edges::frame(edges, false);
    let shown = (
        &beneath.buffer_float,
        &drawn.terminals,
        (
            menu_shown,
            beneath.no_row || beneath.list_empty,
            frame,
            beneath.asked.marked.clone(),
        ),
    );
    on_grid(
        list,
        editor.float_origin(editor.buffer_float_family()),
        |list| {
            let drawn = (&beneath.icons[..], &beneath.boxes[..], copy_float);
            float::buffer_float_panes(editor, shown, drawn, list);
        },
    );
    under
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::frame::FrameSize;

    use super::*;
    use crate::sessions::native::described::Description;

    /// The rows of a description's code have the band to the float's edge, each block's its own, and
    /// the row that names the server none (ADR 0351).
    #[test]
    fn a_descriptions_code_has_a_band_as_wide_as_the_float() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t.rs", "main"));
        editor.set_frame_size(FrameSize {
            rows: 40,
            columns: 60,
        });
        let description = Description::new("```\na\n\nb\n```\nText.\n```\nc\n```\n");
        let (drawn, _) = description.drawn();
        assert_eq!(drawn, "a\n\nb\n\nText.\n\nc");
        let at = editor.ask_at();
        assert!(editor.show_hover(at, "fake", &drawn));
        let start = "fake\n".len();
        let mut beneath = Beneath {
            hover_code: (description.code().into_iter())
                .map(|at| start + at.start..start + at.end)
                .collect(),
            ..Beneath::default()
        };
        beneath.fill(&editor);
        let inner = editor.hover_layout().unwrap().inner;
        let bands = |beneath: &Beneath| -> Vec<(usize, usize)> {
            let [(face, cells)] = beneath.hover_fills();
            assert_eq!(face, Face::Text);
            assert!((cells.iter()).all(|c| (c.column, c.columns) == (inner.column, inner.columns)));
            (cells.iter())
                .map(|c| (c.row - inner.row, c.rows))
                .collect()
        };
        assert_eq!(bands(&beneath), [(1, 3), (7, 1)]);
        beneath.hover_code.clear();
        beneath.fill(&editor);
        assert!(bands(&beneath).is_empty());
    }
}
