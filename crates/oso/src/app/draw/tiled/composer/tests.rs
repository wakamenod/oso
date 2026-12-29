//! Tests of a composer's float (ADR 0308): its panel in the frame every float has, over its host's
//! text and under every other float, its text and gutter over it; and none for anything else.
//!
//! Must not depend on: the window or the renderer; a frame's panes are read.

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FrameSize, Way};

use oso_core::window::{DockSlot, WindowId};
use oso_render::{Face, FloatFill, Layer, PaneId};

use super::{OVER_TEXT, PANEL, TEXT, said};
use crate::app::draw::tiled::composer;
use crate::app::draw::tiled::{Part, pane_id, statuses_into};
use crate::app::draw::{Cells, with_frame};
use crate::app::sessions::NativeSessions;
use crate::sessions::list::SpaceBands;
use crate::terminal::hosted::Terminals;

/// An editor on a session's buffer, with nothing docked, and that buffer.
fn session(rows: usize, columns: usize) -> (Editor, BufferId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows, columns });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    (editor, host)
}

/// `host`'s `slot` shows a buffer of `mode` with `text`: its window.
fn dock(
    editor: &mut Editor,
    (host, slot): (BufferId, DockSlot),
    mode: Mode,
    text: &str,
) -> WindowId {
    let id = editor.add_internal_buffer(format!("*{slot:?} {mode:?} {}*", text.len()), mode);
    editor.set_internal_text(id, text);
    editor.set_dock(host, slot, Some(id));
    editor.dock_window(host, slot).unwrap()
}

/// What a frame of `editor` draws of window `id`, but its signs: each pane's id, region, layer and
/// background, and the cells, fill and edge of a panel.
type Drawn = (
    PaneId,
    CellRect,
    Layer,
    Option<Face>,
    Option<(CellRect, FloatFill, Face)>,
);

fn drawn(editor: &Editor, id: WindowId) -> Vec<Drawn> {
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let natives = NativeSessions::saying("", None);
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let shown = (editor, &terminals, &bands, Some(&natives));
    let ids =
        [Part::Text, Part::Gutter, Part::Placeholder, Part::Float].map(|part| pane_id(id, part));
    with_frame(shown, None, &statuses, &mut Cells::default(), |panes| {
        (panes.iter())
            .filter(|pane| ids.contains(&pane.id))
            .map(|pane| {
                let panel =
                    (pane.panel.as_ref()).map(|panel| (panel.cells, panel.fill, panel.edge));
                (pane.id, pane.region, pane.layer, pane.background, panel)
            })
            .collect()
    })
}

/// Whether `window`, a composer's, floats: its panel around its cells in the composer's fill and a
/// card's edge, its host's gutter and text its region; its text and gutter over it with no
/// background of their own, and its placeholder over its text if it is `empty`.
fn assert_floats(editor: &Editor, window: WindowId, empty: bool) {
    let regions = *editor.regions(window).unwrap();
    let float = editor.frame().floated(window).expect("it floats");
    let id = |part| pane_id(window, part);
    let host = (editor.frame().windows().iter())
        .map(|(_, regions)| regions.area())
        .find(|area| {
            area.column < float.column
                && float.column + float.columns < area.column + area.columns
                && area.row <= float.row
                && float.row + float.rows <= area.row + area.rows
        })
        .unwrap();
    let mut wanted = vec![(id(Part::Text), regions.text, TEXT, None, None)];
    if empty {
        let region = CellRect {
            column: regions.text.column + 1,
            columns: regions.text.columns - 1,
            rows: 1,
            ..regions.text
        };
        wanted.push((id(Part::Placeholder), region, OVER_TEXT, None, None));
    }
    wanted.push((id(Part::Gutter), regions.gutter, TEXT, None, None));
    let panel = Some((float, FloatFill::Composer, Face::PaneEdge));
    wanted.push((id(Part::Float), host, PANEL, None, panel));
    assert_eq!(drawn(editor, window), wanted);
    assert!(
        Layer::EDGE < PANEL && OVER_TEXT < Layer::FLOAT,
        "under every other float"
    );
}

/// Whether a frame of `editor` draws `window` carved, with no panel, on the float's face.
fn assert_carved(editor: &Editor, window: WindowId) {
    assert_eq!(editor.frame().floated(window), None);
    let drawn = drawn(editor, window);
    assert!(
        drawn
            .iter()
            .all(|(_, _, layer, _, panel)| { panel.is_none() && *layer < Layer::EDGE })
    );
}

#[test]
fn a_composer_floats_over_its_gutter_and_its_text_at_every_width() {
    for columns in [20, 60, 100, 120] {
        let (mut editor, host) = session(24, columns);
        let composer = dock(&mut editor, (host, DockSlot::Composer), Mode::Composer, "");
        assert_floats(&editor, composer, true);
        editor.select_window(composer);
        assert_floats(&editor, composer, true);
        let buffer = editor.window_by_id(composer).unwrap().buffer();
        editor.set_internal_text(buffer, "one\ntwo\nthree");
        editor.set_frame_size(FrameSize { rows: 24, columns });
        assert_eq!(editor.regions(composer).unwrap().text.rows, 3);
        assert_floats(&editor, composer, false);
    }
}

/// An empty composer takes none of its host's rows, nor does the footer, which is inside its float
/// under its text; it has no current line's band, and the wheel over its float, its footer and its
/// edges among it, scrolls it.
#[test]
fn a_composers_text_is_in_its_own_row_inside_its_float() {
    let (mut editor, host) = session(24, 80);
    let tree = editor.window().id();
    let before = editor.regions(tree).unwrap().text.rows;
    let composer = dock(&mut editor, (host, DockSlot::Composer), Mode::Composer, "");
    assert_eq!(editor.regions(tree).unwrap().text.rows, before);
    editor.set_footer(host, Some(String::new()));
    assert_eq!(editor.regions(tree).unwrap().text.rows, before);
    editor.select_window(composer);
    let text = editor.regions(composer).unwrap().text;
    let float = editor.frame().floated(composer).unwrap();
    assert_eq!((float.row + 1, float.rows), (text.row, 4));
    let mut screen = oso_core::window::Screen::default();
    editor.screen_of(composer, &mut screen);
    assert_eq!(editor.current_line_cells(composer, &screen), None);
    let footer = editor.frame().footer(tree).unwrap();
    assert_eq!(footer.row, text.row + 1, "the footer under its text");
    let wheel = |(row, column)| editor.wheel_window(Some((row, column)));
    let edges = [
        (float.row, 40),
        (text.row, float.column),
        (footer.row, 40),
        (float.row + 3, 40),
    ];
    assert_eq!(edges.map(wheel), [composer; 4]);
    assert_eq!(wheel((text.row, 0)), tree, "beside it, the transcript");
    assert_eq!(wheel((float.row - 1, 40)), tree);
}

#[test]
fn the_strip_and_another_dock_are_carved_under_the_composers_float() {
    let (mut editor, host) = session(24, 80);
    let other = dock(
        &mut editor,
        (host, DockSlot::Request),
        Mode::Fundamental,
        "y  approve",
    );
    let strip = dock(
        &mut editor,
        (host, DockSlot::Strip),
        Mode::Fundamental,
        "▸ Tasks (1/2)",
    );
    let composer = dock(&mut editor, (host, DockSlot::Composer), Mode::Composer, "");
    assert_floats(&editor, composer, true);
    assert_carved(&editor, other);
    assert_carved(&editor, strip);
    let float = editor.frame().floated(composer).unwrap();
    let top = |id| editor.regions(id).unwrap().text.row;
    assert_eq!(
        top(strip),
        float.row + float.rows,
        "the float stands above them"
    );
}

/// A request's line is right above the float, over its host's text on a request's face, however many rows
/// it and the draft have; the float keeps its rows and its footer, and its edge is lit while the keys go
/// to it alone. With no composer, or too few rows for both, the line is carved.
#[test]
fn a_requests_line_is_drawn_right_above_the_composers_float() {
    let edge_of = |editor: &Editor, composer| {
        let panes = drawn(editor, composer);
        panes.iter().find_map(|pane| pane.4).map(|panel| panel.2)
    };
    for (draft, rows) in [("", 1), ("", 3), ("one\ntwo", 2)] {
        let (mut editor, host) = session(24, 60);
        let tree = editor.window().id();
        editor.set_footer(host, Some(String::new()));
        let composer = dock(
            &mut editor,
            (host, DockSlot::Composer),
            Mode::Composer,
            draft,
        );
        let float = editor.frame().floated(composer).unwrap();
        let footer = editor.frame().footer(tree);
        assert_eq!(composer::covered_from(&editor, host), Some(float.row));
        let text = vec!["y  allow"; rows].join("\n");
        let line = dock(&mut editor, (host, DockSlot::Request), Mode::Request, &text);
        assert!(composer::is_line_above(&editor, line));
        assert_eq!(editor.frame().floated(composer), Some(float), "as it was");
        assert!(footer.is_some() && editor.frame().footer(tree) == footer);
        let its = editor.regions(line).unwrap().text;
        assert_eq!((its.row + its.rows, its.rows), (float.row, rows));
        assert_eq!(composer::covered_from(&editor, host), Some(its.row));
        assert_eq!(
            drawn(&editor, line)[0],
            (
                pane_id(line, Part::Text),
                its,
                TEXT,
                Some(Face::Request),
                None
            )
        );
        assert_eq!(edge_of(&editor, composer), Some(Face::PaneEdge));
        for (window, edge) in [(line, Face::PaneEdge), (composer, Face::PaneEdgeFocused)] {
            editor.select_window(window);
            assert_eq!(lit(&editor, composer), edge);
        }
        // Too few rows for the line and the float: the line alone, whole, over the text's end.
        editor.set_frame_size(FrameSize {
            rows: 7 + rows,
            columns: 60,
        });
        assert_eq!(editor.frame().floated(composer), None);
        assert_eq!(editor.regions(line).unwrap().text.rows, rows);
        assert!(!composer::is_line_above(&editor, line));
        assert_carved(&editor, line);
    }
}

/// The edge of `composer`'s float while oso has the focus.
fn lit(editor: &Editor, composer: WindowId) -> Face {
    said::edge_face(editor, None, true, composer)
}

#[test]
fn another_buffer_in_the_composers_place_is_carved() {
    for mode in [Mode::Request, Mode::Fundamental, Mode::Answer] {
        let (mut editor, host) = session(24, 80);
        let id = dock(&mut editor, (host, DockSlot::Composer), mode, "");
        assert_carved(&editor, id);
    }
}

#[test]
fn a_secret_composer_floats_with_no_placeholder() {
    let (mut editor, host) = session(24, 80);
    let mut secret = Buffer::visiting(std::path::PathBuf::from("/tmp/.env"));
    secret.set_mode(Mode::Composer);
    let secret = editor.add_buffer(secret);
    editor.set_dock(host, DockSlot::Composer, Some(secret));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    assert_floats(&editor, composer, false);
}

/// Of a session in two windows only the one that carries its docks has the float, a cell in from
/// its sides, and a host too short for it has none.
#[test]
fn only_the_window_that_carries_the_docks_has_it_and_a_short_one_none() {
    let (mut editor, host) = session(24, 120);
    let composer = dock(&mut editor, (host, DockSlot::Composer), Mode::Composer, "");
    let first = editor.window().id();
    editor.split_window(Way::Across, false).unwrap();
    assert_floats(&editor, composer, true);
    let other = (editor.frame().windows().iter())
        .map(|(id, _)| *id)
        .find(|&id| id != first && id != composer)
        .unwrap();
    editor.select_window(other);
    let area = |id| editor.regions(id).unwrap().area();
    let float = editor.frame().floated(composer).unwrap();
    assert_eq!(float.column, area(other).column + 1);
    assert_eq!(float.columns, area(other).columns - 2);
    assert_floats(&editor, composer, true);
    editor.set_frame_size(FrameSize {
        rows: 8,
        columns: 120,
    });
    assert!(
        editor.regions(composer).is_none_or(|r| r.text.rows == 0),
        "hidden"
    );
    assert!(drawn(&editor, composer).is_empty());
}

/// A host that gives its composer fewer rows than its text: the float is as high as the rows that
/// show, and the host keeps 4 above it.
#[test]
fn a_composer_cut_by_a_short_host_floats_at_the_rows_that_show() {
    let (mut editor, host) = session(14, 80);
    let composer = dock(
        &mut editor,
        (host, DockSlot::Composer),
        Mode::Composer,
        "1\n2\n3\n4\n5\n6\n7\n8\n9",
    );
    let rows = editor.regions(composer).unwrap().text.rows;
    assert!(rows < 9);
    let float = editor.frame().floated(composer).unwrap();
    let tree = editor.window().id();
    assert_eq!(float.rows, rows + 2);
    assert_eq!(float.row, editor.regions(tree).unwrap().text.row + 4);
    assert_floats(&editor, composer, false);
}

/// In no frame do two panes of one layer overlap as a session's buffers go, one after another, as the
/// renderer asks: the composer, its host, and with a request's line or a strip docked too.
#[test]
fn no_panes_of_a_layer_overlap_as_a_sessions_buffers_go() {
    fn apart(editor: &Editor, when: &str) {
        let (terminals, bands) = (Terminals::default(), SpaceBands::default());
        let natives = NativeSessions::saying("", None);
        let mut statuses = Vec::new();
        statuses_into(editor, &mut statuses);
        let shown = (editor, &terminals, &bands, Some(&natives));
        with_frame(shown, None, &statuses, &mut Cells::default(), |panes| {
            for (at, a) in panes.iter().enumerate() {
                for b in panes[..at].iter().filter(|b| b.layer == a.layer) {
                    let (a_cells, b_cells) = (a.region, b.region);
                    let along = |a: usize, a_len: usize, b: usize, b_len: usize| {
                        a < b + b_len && b < a + a_len
                    };
                    let meet = along(a_cells.row, a_cells.rows, b_cells.row, b_cells.rows)
                        && along(
                            a_cells.column,
                            a_cells.columns,
                            b_cells.column,
                            b_cells.columns,
                        );
                    assert!(!meet, "{when}: {:?} is on {:?}", a.id, b.id);
                }
            }
        });
    }
    let others = [
        None,
        Some((DockSlot::Request, Mode::Request)),
        Some((DockSlot::Strip, Mode::Fundamental)),
    ];
    for rows in [4, 6, 8, 10, 14, 24, 40] {
        for columns in (10..130).step_by(17) {
            for other in others {
                for host_first in [false, true] {
                    let (mut editor, host) = session(rows, columns);
                    let window = dock(&mut editor, (host, DockSlot::Composer), Mode::Composer, "");
                    let draft = editor.window_by_id(window).unwrap().buffer();
                    if let Some((slot, mode)) = other {
                        dock(&mut editor, (host, slot), mode, "keys");
                    }
                    let when = format!("{rows} by {columns}, {other:?}, host first {host_first}");
                    apart(&editor, &when);
                    let gone = if host_first {
                        [host, draft]
                    } else {
                        [draft, host]
                    };
                    for id in gone {
                        editor.kill_buffer(id);
                        apart(&editor, &when);
                    }
                    assert!(editor.dock_window(host, DockSlot::Composer).is_none());
                }
            }
        }
    }
}
