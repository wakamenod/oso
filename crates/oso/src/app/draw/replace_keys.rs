//! The keys of a query-replace that asks, beside its line (ADR 0113): on the echo row, in the
//! search card or on a page's ask line, in the look of a float's edge keys (ADR 0315). Those that
//! do not fit go from the end, and none shows while a message has the row.
//!
//! Must not depend on: key presses or commands; `edges` works the keys' words out.

use oso_core::editor::{Editor, Status};
use oso_core::frame::{CellRect, FloatFamily};
use oso_core::minibuffer::cells_of;
use oso_render::{Bands, Face, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Rules, Span};

use super::edges::EdgeKeys;

/// The pane's id, after the search card's.
const KEYS: PaneId = PaneId((1 << 30) + 4);
/// The cells between the line and the keys.
const GAP: usize = 3;

/// The keys beside a query-replace's line, for one frame.
pub(super) struct ReplaceKeys<'a> {
    spans: Vec<Span<'a>>,
    at: CellRect,
    origin: Option<[u32; 2]>,
}

impl<'a> ReplaceKeys<'a> {
    /// Them, if a query-replace asks, its line shows as `status` says, and one fits.
    pub(super) fn of(editor: &Editor, status: &Status, keys: &'a EdgeKeys) -> Option<Self> {
        if !status.replace_asks {
            return None;
        }
        let (line, before, origin) = match editor.search_card() {
            Some(_) if super::toast::takes_ask_line(editor, status) => return None,
            Some(card) => {
                let on_page = super::toast::ask_line(editor).is_some();
                let origin = (!on_page).then(|| editor.float_origin(FloatFamily::Card));
                (card, cells_of(&status.search), origin)
            }
            None => {
                let warnings = cells_of(status.echo_warnings());
                (editor.frame().echo, warnings + cells_of(&status.echo), None)
            }
        };
        let room = line.columns.saturating_sub(before + GAP);
        let mut spans = Vec::new();
        let mut width = 0;
        let quiet = |text| Span {
            text,
            face: Face::Prompt,
        };
        for (key, verb) in keys.replace() {
            let gap = if spans.is_empty() { 0 } else { 2 };
            let cells = gap + cells_of(key) + 1 + cells_of(verb);
            if width + cells > room {
                break;
            }
            if gap > 0 {
                spans.push(quiet("  "));
            }
            let key = Span {
                text: key,
                face: Face::Key,
            };
            spans.extend([key, quiet(" "), quiet(verb)]);
            width += cells;
        }
        (width > 0).then_some(Self {
            spans,
            at: CellRect {
                column: line.column + before + GAP,
                columns: width,
                ..line
            },
            origin,
        })
    }

    pub(super) fn lines(&'a self) -> [&'a [Span<'a>]; 1] {
        [&self.spans]
    }

    /// Adds their pane to `list`.
    pub(super) fn pane<'b>(&self, lines: &'b [&'b [Span<'b>]; 1], list: &mut Vec<Pane<'b>>) {
        list.push(Pane {
            id: KEYS,
            region: self.at,
            layer: Layer(Layer::FLOAT_CONTENT.0 + 4),
            origin: self.origin,
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(lines),
            dim: 0.0,
            lift: Lift::NONE,
        });
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::editor::{Editor, ReplaceAnswer};
    use oso_core::frame::FrameSize;
    use oso_render::PaneContent;

    use super::{KEYS, cells_of};
    use crate::app::draw::{Cells, statuses_into, with_panes};
    use crate::dispatch::Dispatcher;

    /// An editor of `columns` cells that asks about the first `foo`.
    fn asking(columns: usize) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "foo\nfoo\nfoo\n"));
        editor.set_frame_size(FrameSize { rows: 24, columns });
        editor.replace_begin("foo", "bar", false).unwrap();
        editor
    }

    /// The keys a frame draws, and the cells from the end of the line before them.
    fn drawn(editor: &Editor) -> Option<(String, usize)> {
        let mut statuses = Vec::new();
        statuses_into(editor, &mut statuses);
        let status = &statuses[0].1;
        let mut cells = Cells::default();
        cells.looks.toasts = editor.toasts();
        cells.edge_keys.update(editor, &Dispatcher::new(), None);
        let card = editor.search_card();
        let (line, said) = match card {
            Some(card) => (card, &status.search),
            None => (editor.frame().echo, &status.echo),
        };
        let end = line.column + cells_of(said);
        with_panes(editor, &statuses, &mut cells, |panes| {
            let pane = panes.iter().find(|pane| pane.id == KEYS)?;
            let PaneContent::Lines(lines) = &pane.content else {
                panic!("lines");
            };
            let region = pane.region;
            assert_eq!(region.row, line.row);
            assert!(region.column + region.columns <= line.column + line.columns);
            let text = lines[0].iter().map(|span| span.text).collect();
            Some((text, region.column - end))
        })
    }

    #[test]
    fn the_keys_are_beside_the_line_and_go_from_the_end_where_they_do_not_fit() {
        let all = "y replace  n skip  ! all the rest  q stop";
        assert_eq!(drawn(&asking(120)), Some((all.to_owned(), 3)));
        assert_eq!(
            drawn(&asking(80)),
            Some(("y replace  n skip".to_owned(), 3))
        );
        assert_eq!(drawn(&asking(62)), Some(("y replace".to_owned(), 3)));
        assert_eq!(drawn(&asking(55)), None);
    }

    #[test]
    fn they_are_in_the_search_card_and_stay_there_beside_a_message() {
        let mut editor = asking(120);
        editor.begin_command();
        editor.message("Saved a.txt");
        editor.end_command();
        assert_eq!(drawn(&editor), None, "a command's message has the echo row");
        editor.set_toasts(true);
        let all = "y replace  n skip  ! all the rest  q stop";
        assert_eq!(drawn(&editor), Some((all.to_owned(), 3)));
    }

    #[test]
    fn none_shows_while_the_line_has_every_key() {
        let mut editor = asking(120);
        editor.replace_answer(ReplaceAnswer::Help);
        assert_eq!(drawn(&editor), None);
    }
}
