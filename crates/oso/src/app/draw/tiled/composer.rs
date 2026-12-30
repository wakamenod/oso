//! A native session's composer as its window is drawn (ADR 0170, ADR 0308): a float over the bottom
//! of its transcript's text, in the one frame every float has (ADR 0299), on the text's background,
//! its text and gutter over that panel, and under its text the session's footer with what its send
//! key does.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - The float is the composer's, so that it shows where a text to send is written: a card, the
//!   strip, a line with no float and any other buffer docked in the composer's place are carved rows
//!   of their host.
//! - Its session's request's line lies over the host's text right above the float while one waits
//!   (ADR 0353), on a request's face, as nothing of the host's may show through it.
//! - Its layers are under every other float's and over its host's panes and its card's edge: it is
//!   part of its host's window, on its host's grid (ADR 0298), and a prompt, a view or a toast goes
//!   over it.
//! - A hidden draft's pill and the mark of rows below are floats of their own, on the floats'
//!   layers; another float over them, such as a call's questions, hides them whole.
//! - The row above it says what its session does, over its host's text (`doing`).

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::{DockSlot, Window, WindowId};
use oso_render::{Bands, FloatFill, Layer, Lift, Pane, PaneContent, PaneRows, Panel, Rules};

use super::{Drawn, Part, pane_id};
use crate::app::motion::Motion;
use crate::app::sessions::NativeSessions;

pub(in crate::app::draw) mod below;
pub(in crate::app::draw) mod doing;
pub(in crate::app::draw) mod pill;
pub(in crate::app::draw) mod said;
pub(super) mod shell;

/// The composer's panel: over its host's panes and its card's edge, under every other float.
pub(super) const PANEL: Layer = Layer(Layer::EDGE.0 + 1);

/// The composer's text and gutter, over its panel.
pub(super) const TEXT: Layer = Layer(PANEL.0 + 1);

/// What goes over the composer's text: its placeholder.
pub(super) const OVER_TEXT: Layer = Layer(TEXT.0 + 1);

/// Takes out of `list` each hidden draft's pill and mark of rows below, both its panes, that
/// another pane of its layer overlaps, such as a float that shows a buffer: that float would
/// cover it, and the renderer draws no two panes of one layer over each other.
pub(in crate::app::draw) fn give_way(list: &mut Vec<Pane<'_>>) {
    // A pill's or a mark's two panes, by the id of its first, if `pane` is one of them.
    let pair = |pane: &Pane<'_>| {
        let id = pane.id.0;
        (pill::PILL_PANES..below::BELOW_PANES + (1 << 28))
            .contains(&id)
            .then_some(id - id % 2)
    };
    let overlap = |a: CellRect, b: CellRect| {
        a.row < b.row + b.rows
            && b.row < a.row + a.rows
            && a.column < b.column + b.columns
            && b.column < a.column + a.columns
    };
    let mut covered = Vec::new();
    for ours in list.iter().filter(|pane| pair(pane).is_some()) {
        let other = |pane: &&Pane<'_>| pair(pane).is_none() && pane.layer == ours.layer;
        if list
            .iter()
            .filter(other)
            .any(|pane| overlap(pane.region, ours.region))
        {
            covered.extend(pair(ours));
        }
    }
    if !covered.is_empty() {
        list.retain(|pane| pair(pane).is_none_or(|first| !covered.contains(&first)));
    }
}

/// Whether window `id` is a composer's. A question's answer, once one is written in the composer's
/// place (ADR 0182, R2), is carved from its host, which the editor's docks decide by the same test,
/// and not its keys, which the footer asks for: the two are then apart.
pub(super) fn is_composer(editor: &Editor, id: WindowId) -> bool {
    (editor.window_by_id(id))
        .filter(|window| matches!(window.docked(), Some((_, DockSlot::Composer))))
        .is_some_and(|window| editor.shown(window).mode() == Mode::Composer)
}

/// The cells of the float window `id` lies in, if it floats (ADR 0308): a composer's.
pub(super) fn float_of(editor: &Editor, id: WindowId) -> Option<CellRect> {
    let (_, slot) = editor.window_by_id(id)?.docked()?;
    (editor.frame().floated(id)).filter(|_| matches!(slot, DockSlot::Composer))
}

/// Whether window `id` is a request's line that lies over its host's text, above the composer's float
/// (ADR 0353).
pub(super) fn is_line_above(editor: &Editor, id: WindowId) -> bool {
    let docked = editor.window_by_id(id).and_then(Window::docked);
    docked.is_some_and(|(_, slot)| matches!(slot, DockSlot::Request))
        && editor.frame().floated(id).is_some()
}

/// The first row of what lies over the bottom of the text of the window that carries what is docked
/// under `host`: its composer's float, or its request's line above that. None where neither does. The
/// one answer for what is drawn above them and for what of a request was read.
pub(in crate::app) fn covered_from(editor: &Editor, host: BufferId) -> Option<usize> {
    [DockSlot::Request, DockSlot::Composer]
        .into_iter()
        .filter_map(|slot| editor.frame().floated(editor.dock_window(host, slot)?))
        .map(|cells| cells.row)
        .min()
}

/// The cells of `host`'s session's footer where it is inside its composer's float, under its text
/// (ADR 0308, as amended): none while the composer does not float, or has no room for it.
pub(super) fn band_of(editor: &Editor, host: BufferId) -> Option<CellRect> {
    let composer = editor.dock_window(host, DockSlot::Composer)?;
    let float = float_of(editor, composer).filter(|_| is_composer(editor, composer))?;
    let row = editor.frame().footer(editor.dock_carrier(host)?)?;
    (float.row..float.row + float.rows)
        .contains(&row.row)
        .then_some(row)
}

/// The cells of the row of `host`'s composer's float that says what goes with its draft (ADR 0373):
/// none while nothing does, or it has no room for it.
pub(super) fn attached_of(editor: &Editor, host: BufferId) -> Option<CellRect> {
    band_of(editor, host)?;
    editor.frame().attached(editor.dock_carrier(host)?)
}

/// The layer of window `id`'s text, gutter and placeholder: over its panel if it floats, a request's
/// line above it over the panel's shadow too; else as a tiled window's, its placeholder just over its
/// text.
pub(super) fn layers_of(editor: &Editor, id: WindowId) -> [Layer; 2] {
    if float_of(editor, id).is_some() || is_line_above(editor, id) {
        [TEXT, OVER_TEXT]
    } else {
        [Layer::TILED, Layer(Layer::TILED.0 + 1)]
    }
}

/// Pushes the panel of docked window `id`, if it floats: the float's frame around its cells, on the
/// text's background, its shadow reaching into its host's gutter and text, its edge lit while its
/// keys go to it; and the row under its text, as `drawn` has it.
pub(super) fn panel_pane<'a>(
    editor: &Editor,
    drawn: &Drawn<'a>,
    id: WindowId,
    list: &mut Vec<Pane<'a>>,
) {
    let Some(cells) = float_of(editor, id) else {
        return;
    };
    // Its host's gutter and text: what it is about, its anchor (ADR 0315).
    let host = (editor.frame().windows().iter())
        .filter(|(_, regions)| {
            let area = regions.area();
            area.column < cells.column
                && cells.column + cells.columns < area.column + area.columns
                && area.row <= cells.row
                && cells.row + cells.rows <= area.row + area.rows
        })
        .map(|(_, regions)| regions.area())
        .next()
        .unwrap_or(cells);
    list.push(Pane {
        id: pane_id(id, Part::Float),
        region: host,
        layer: PANEL,
        origin: None,
        background: None,
        panel: Some(Panel {
            cells,
            field: None,
            field_room: cells,
            keys: &[],
            selected: None,
            marked: None,
            fill: FloatFill::Composer,
            edge: said::edge_face(editor, drawn.natives, drawn.looks.focused, id),
            chips: &[],
            inside: oso_render::Inside::NONE,
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    });
    said::pane(drawn.said, id, list);
}

/// Lights the edge of each composer that the person showed a moment ago (ADR 0299, "The composer's
/// light"): its panel alone, so that its text is as it is in the first frame.
pub(in crate::app::draw) fn lit(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    motion: &mut Motion,
    list: &mut [Pane<'_>],
) {
    let transcripts = natives.into_iter().flat_map(NativeSessions::transcripts);
    for host in transcripts.filter(|&host| editor.dock_carrier(host).is_some()) {
        let Some(composer) = editor.dock_window(host, DockSlot::Composer) else {
            continue;
        };
        let lift = motion.composer(composer, editor.dock_hidden(host, DockSlot::Composer));
        if lift != Lift::NONE {
            let panel = pane_id(composer, Part::Float);
            for pane in list.iter_mut().filter(|pane| pane.id == panel) {
                pane.lift = lift;
            }
        }
    }
}

/// The composer of the session the selected tiled window shows, for the dev socket: whether the
/// person hid it, its send's mark, what shows of what its send does, its float's cells, its pill,
/// what the row above it says its session does, and the mark of rows below its transcript's view in
/// the window that carries it.
#[cfg(feature = "dev")]
pub(in crate::app::draw) fn dev_state(
    editor: &Editor,
    natives: &crate::app::sessions::NativeSessions,
) -> serde_json::Value {
    use serde_json::json;
    let selected = editor.tiled().0;
    let host = selected
        .docked()
        .map_or(selected.buffer(), |(host, _)| host);
    let Some(composer) = editor.dock_window(host, DockSlot::Composer) else {
        return serde_json::Value::Null;
    };
    let rect = |c: CellRect| json!({ "row": c.row, "column": c.column, "rows": c.rows, "columns": c.columns });
    let rows = said::rows(editor, Some(natives));
    let sends = (rows.iter().find(|row| row.id == composer))
        .map(|row| row.right.1.iter().map(|span| span.text).collect::<String>());
    let goes = (rows.iter().find(|row| row.id == composer))
        .and_then(|row| row.attached.as_ref())
        .map(|(_, [_, words])| words.text.to_owned());
    let pill = (pill::pills(editor, Some(natives)).into_iter())
        .find(|pill| pill.host == host)
        .map(|pill| json!({ "text": pill.text, "rect": rect(pill.cells) }));
    let pills = pill::pills(editor, Some(natives));
    let carrier = editor.dock_carrier(host);
    let below = (below::marks(editor, &pills, &mut below::Seen::new()).into_iter())
        .find(|mark| Some(mark.window) == carrier)
        .map(|mark| json!({ "rows": mark.rows, "rect": rect(mark.cells) }));
    json!({
        "hidden": editor.dock_hidden(host, DockSlot::Composer),
        "mark": natives.says(host).map(|says| says.outcome.mark()),
        "rect": editor.frame().floated(composer).map(rect),
        "pill": pill,
        "below": below,
        "doing": carrier.and_then(|carrier| doing::said(editor, natives, carrier)),
        "sends": sends,
        "goes": goes,
    })
}

#[cfg(test)]
mod tests;
