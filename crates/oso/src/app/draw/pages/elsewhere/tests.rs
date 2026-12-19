//! Tests of the chip over a page's dimmed picture, where another window has its view (ADR 0313,
//! as amended).
//!
//! Must not depend on: the browser or the window layer; a frame only reads the editor's state.

use std::sync::Arc;

use oso_core::buffer::{PageLine, PageSecurity};
use oso_core::editor::{AgentChannel, Editor};
use oso_core::frame::{FrameSize, Way, WindowLine};
use oso_core::window::WindowId;
use oso_render::{Layer, PaneContent, PaneImage};

use crate::app::draw::pages::{PageDrawn, PageShows};
use crate::app::draw::tiled::statuses_into;
use crate::app::draw::{Cells, with_panes};

/// A frame of `columns` with a page that is not secure in both of its windows, the left one
/// selected and the page's view in the right one: the editor and the two windows.
fn split(line: WindowLine, columns: usize) -> (Editor, [WindowId; 2]) {
    let mut editor = Editor::default();
    editor.set_window_line(line);
    editor.set_frame_size(FrameSize { rows: 30, columns });
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    let left = editor.window().id();
    let right = editor.split_window(Way::Across, false).unwrap();
    editor.set_page_line(
        page,
        PageLine {
            security: PageSecurity::NotSecure,
            origin: "example.com".into(),
            ..PageLine::default()
        },
    );
    editor.set_agent_channel(AgentChannel::Connected);
    (editor, [left, right])
}

/// What the frame draws as text in window `picture`, row by row from its text's top, each piece
/// with the column it starts at, where it shows the page's picture, once there is one, and
/// window `live` has the page's view.
fn rows_with(
    editor: &Editor,
    [picture, live]: [WindowId; 2],
    image: Option<PaneImage>,
) -> Vec<(usize, usize, String)> {
    let mut cells = Cells::default();
    cells.looks.toasts = editor.toasts();
    cells.pages.push(PageDrawn {
        window: live,
        shows: PageShows::Live,
    });
    cells.pages.push(PageDrawn {
        window: picture,
        shows: PageShows::Elsewhere(image),
    });
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let text = editor.frame().regions(picture).unwrap().text;
    with_panes(editor, &statuses, &mut cells, |panes| {
        let mut rows: Vec<_> = (panes.iter())
            .filter(|pane| pane.layer < Layer::FLOAT)
            .filter(|pane| {
                (text.row..text.row + text.rows).contains(&pane.region.row)
                    && (text.column..text.column + text.columns).contains(&pane.region.column)
            })
            .flat_map(|pane| {
                let (top, column) = (pane.region.row - text.row, pane.region.column - text.column);
                let lines = match pane.content {
                    PaneContent::Lines(lines) => lines,
                    // The picture goes down to the window's last row.
                    PaneContent::Image(_) => {
                        assert_eq!(top + pane.region.rows, text.rows);
                        return vec![at(top, column, PICTURE)];
                    }
                    _ => &[],
                };
                (lines.iter().take(pane.region.rows).enumerate())
                    .filter(|(_, line)| !line.is_empty())
                    .map(|(row, line)| {
                        let said: String = line.iter().map(|span| span.text).collect();
                        at(top + row, column, &said)
                    })
                    .collect()
            })
            .collect();
        rows.sort();
        rows
    })
}

fn rows(editor: &Editor, windows: [WindowId; 2]) -> Vec<(usize, usize, String)> {
    let image = PaneImage {
        id: 1,
        version: 1,
        keep: false,
        width: 2,
        height: 1,
        pixels: Arc::from(vec![0u8; 8]),
    };
    rows_with(editor, windows, Some(image))
}

const LINE: &str = "Shown in another window.";

/// What [`rows`] gives for the picture.
const PICTURE: &str = "(the picture)";

fn at(row: usize, column: usize, text: &str) -> (usize, usize, String) {
    (row, column, text.to_owned())
}

#[test]
fn the_selected_window_s_picture_of_a_page_has_the_page_s_status_chip() {
    let (mut editor, windows) = split(WindowLine::Header, 160);
    let said = "Agent  not secure  example.com";
    let columns = editor.frame().regions(windows[0]).unwrap().text.columns;
    // At the right, a column of the page and one of the chip after it.
    let chip = at(0, columns - 2 - said.len(), said);
    assert_eq!(
        rows(&editor, windows),
        [chip.clone(), at(1, 0, LINE), at(2, 0, PICTURE)]
    );
    // Until the first picture comes, over the page's text.
    assert_eq!(rows_with(&editor, windows, None), [chip]);
    // Under toasts the window's warnings have no other place.
    editor.set_toasts(true);
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    assert_eq!(statuses[0].1.warnings, "");
    statuses[0].1.warnings = "[bidi controls] ".to_owned();
    let pages = [PageDrawn {
        window: windows[0],
        shows: PageShows::Elsewhere(None),
    }];
    let chips = super::chips(&editor, &statuses, &pages);
    let said: String = chips[0].said.iter().map(|(text, _)| &text[..]).collect();
    assert_eq!(said, "[bidi controls]  Agent  not secure  example.com");
}

#[test]
fn a_picture_not_selected_has_the_name_pill_with_whether_it_is_secure() {
    let (editor, [left, right]) = split(WindowLine::Header, 160);
    let pill = at(0, 2, "*web: example.com*  not secure");
    assert_eq!(
        rows(&editor, [right, left]),
        [pill, at(1, 0, LINE), at(2, 0, PICTURE)]
    );
}

#[test]
fn under_a_prompt_the_selected_picture_has_the_name_pill_as_the_page_would() {
    let (mut editor, windows) = split(WindowLine::Header, 160);
    editor.ask("Exit?", "keyboard-quit").unwrap();
    let pill = at(0, 2, "*web: example.com*  not secure");
    assert_eq!(
        rows(&editor, windows),
        [pill, at(1, 0, LINE), at(2, 0, PICTURE)]
    );
}

#[test]
fn on_a_narrow_picture_the_security_gives_way_last_and_is_cut_only_alone() {
    let said = |columns| {
        let (editor, windows) = split(WindowLine::Header, columns);
        let width = editor.frame().regions(windows[0]).unwrap().text.columns;
        let rows = rows(&editor, windows);
        assert_eq!(rows[1..], [at(1, 0, LINE), at(2, 0, PICTURE)]);
        for (_, column, text) in &rows[..1] {
            assert!(column + text.chars().count() + 2 <= width, "{rows:?}");
        }
        (width, rows[0].2.clone())
    };
    assert_eq!(said(49), (24, "Agent  not secure  …".to_owned()));
    assert_eq!(said(33), (16, "not secure".to_owned()));
    assert_eq!(said(25), (12, "not sec…".to_owned()));
}

#[test]
fn under_the_modeline_layout_a_picture_has_no_chip_and_its_line_stays_on_its_first_row() {
    let (editor, windows) = split(WindowLine::Modeline, 160);
    assert_eq!(rows(&editor, windows), [at(0, 0, PICTURE), at(0, 0, LINE)]);
    let [left, right] = windows;
    assert_eq!(
        rows(&editor, [right, left]),
        [at(0, 0, PICTURE), at(0, 0, LINE)]
    );
}
