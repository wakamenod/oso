//! Tests of a hidden composer's pill (ADR 0308, Q6): where it is, what it says as it narrows,
//! that it is a float, and that a click finds it.
//!
//! Must not depend on: the window or the renderer; a frame's panes are read.

use oso_core::buffer::{Buffer, BufferId, Mode, Replacement};
use oso_core::display_map::TabWidth;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FrameSize, PixelGrid};
use oso_core::load::decode_all;
use oso_core::window::DockSlot;
use oso_render::{Layer, PaneId};

use super::{PILL_PANES, first_words, pill_at, pills, texts};
use crate::app::draw::tiled::statuses_into;
use crate::app::draw::{Cells, with_frame};
use crate::app::sessions::NativeSessions;
use crate::channel::picture::{Rect, covers};
use crate::sessions::list::SpaceBands;
use crate::sessions::native::sends::Outcome;
use crate::terminal::hosted::Terminals;

/// An editor `rows` by `columns` on a session's transcript whose composer, `composer`, holds
/// `draft`, and sessions that name `i` its key: the editor, the transcript and the sessions.
fn drafted(
    (rows, columns): (usize, usize),
    composer: Buffer,
    draft: &str,
) -> (Editor, BufferId, NativeSessions) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize { rows, columns });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    let composer = editor.add_buffer(composer);
    let typed = Replacement {
        range: 0..0,
        text: draft,
    };
    editor.apply_edits(composer, &[typed]).unwrap();
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    let natives = NativeSessions::sending((host, composer), Outcome::Sends, None);
    (editor, host, natives)
}

fn composer() -> Buffer {
    let mut buffer = Buffer::from_text("*compose: s*", "");
    buffer.set_mode(Mode::Composer);
    buffer
}

/// Each pill's text, and its cells.
fn shown(editor: &Editor, natives: &NativeSessions) -> Vec<(String, CellRect)> {
    (pills(editor, Some(natives)).into_iter())
        .map(|pill| (pill.text, pill.cells))
        .collect()
}

/// The text area of the window that carries `host`'s docks.
fn area(editor: &Editor, host: BufferId) -> CellRect {
    editor
        .regions(editor.dock_carrier(host).unwrap())
        .unwrap()
        .text
}

const DRAFT: &str = "also rename the helper and its tests";

/// Hidden with a draft, the composer leaves a pill on its transcript's last row in view, a
/// column in from its right; shown again, or hidden empty, none.
#[test]
fn a_hidden_draft_leaves_a_pill_over_the_transcripts_last_row_at_the_right() {
    let (mut editor, host, natives) = drafted((30, 120), composer(), DRAFT);
    assert!(shown(&editor, &natives).is_empty(), "it floats");
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    let area = area(&editor, host);
    let [(text, cells)] = &shown(&editor, &natives)[..] else {
        panic!("one pill");
    };
    assert_eq!(text, "✎ draft · \"also rename the h…\" · 36 chars · i");
    assert_eq!(cells.row, area.row + area.rows - 1);
    assert_eq!(cells.column + cells.columns, area.column + area.columns - 1);
    assert!(cells.columns <= area.columns / 2);
    editor.set_dock_hidden(host, DockSlot::Composer, false);
    assert!(shown(&editor, &natives).is_empty(), "shown again");
    let (mut editor, host, natives) = drafted((30, 120), composer(), "");
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    assert!(shown(&editor, &natives).is_empty(), "no draft");
}

/// Narrower, its first words drop first, then its length; with no room for the rest, it is
/// not shown.
#[test]
fn a_narrow_pill_drops_its_first_words_then_its_length() {
    for (columns, says) in [
        (60, Some("✎ draft · 36 chars · i")),
        (40, Some("✎ draft · i")),
        (20, None),
    ] {
        let (mut editor, host, natives) = drafted((30, columns), composer(), DRAFT);
        editor.set_dock_hidden(host, DockSlot::Composer, true);
        let said = shown(&editor, &natives).into_iter().next();
        assert_eq!(said.map(|(text, _)| text).as_deref(), says, "{columns}");
    }
}

/// A secret draft's pill says only that it is secret: neither its words nor its length.
#[test]
fn a_secret_drafts_pill_says_nothing_of_it() {
    let (text, _, count) = texts(true, Some("\"TOKEN=abc\""), Some("9 chars"), Some("i"));
    assert_eq!(text, "✎ draft · secret · i");
    assert_eq!(count, 5);
    // One that holds a secret, hidden; narrow, the word goes, and nothing of the draft comes.
    for (columns, says) in [(120, Some(&*text)), (40, Some("✎ draft · i")), (20, None)] {
        let mut secret = Buffer::visiting(std::path::PathBuf::from("/tmp/.env"));
        secret.apply_load(decode_all(b"", TabWidth::default()));
        secret.set_mode(Mode::Composer);
        let (mut editor, host, natives) = drafted((30, columns), secret, "TOKEN=abc");
        editor.set_dock_hidden(host, DockSlot::Composer, true);
        let said = shown(&editor, &natives).into_iter().next();
        assert_eq!(said.map(|(text, _)| text).as_deref(), says, "{columns}");
    }
}

/// A host too short for the composer's float leaves the pill as the person's hiding does.
#[test]
fn a_host_too_short_for_the_float_leaves_the_pill() {
    let short = (4..12).find(|&rows| {
        let (editor, host, natives) = drafted((rows, 120), composer(), DRAFT);
        let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
        editor.frame().floated(composer).is_none() && shown(&editor, &natives).len() == 1
    });
    assert!(short.is_some());
}

/// Its first words are its text's, control characters and runs of white space as one space,
/// cut at 20 cells with its quotes.
#[test]
fn the_first_words_are_one_line_cut_at_twenty_cells() {
    assert_eq!(first_words(["a\nb\t\tc"].into_iter()), "\"a b c\"");
    assert_eq!(first_words(["  lead", "ing  "].into_iter()), "\"leading\"");
    let cut = first_words([DRAFT].into_iter());
    assert_eq!(cut, "\"also rename the h…\"");
    assert_eq!(oso_core::minibuffer::cells_of(&cut), 20);
}

/// It is a float, which the agent's picture paints over, and a click on it finds its transcript.
#[test]
fn the_pill_is_a_float_and_a_click_finds_it() {
    let (mut editor, host, natives) = drafted((30, 120), composer(), DRAFT);
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let shown = (&editor, &terminals, &bands, Some(&natives));
    let layers = with_frame(shown, None, &statuses, &mut Cells::default(), |panes| {
        [0, 1].map(|part| {
            let id = PaneId(PILL_PANES + part);
            (panes.iter())
                .find(|pane| pane.id == id)
                .map(|pane| pane.layer)
        })
    });
    assert_eq!(layers, [Some(Layer::FLOAT), Some(Layer::FLOAT_CONTENT)]);
    let cells = pills(&editor, Some(&natives))[0].cells;
    let inside = (cells.row, cells.column + 1);
    assert_eq!(
        pill_at(&editor, Some(&natives), inside.0, inside.1),
        Some(host)
    );
    let beside = (cells.row, cells.column.saturating_sub(1));
    assert_eq!(pill_at(&editor, Some(&natives), beside.0, beside.1), None);
}

/// The agent's picture paints the pill over, a cell past it on each side, as it paints every
/// float: its first words never reach an agent, whatever the transcript under it shows.
#[test]
fn the_agents_picture_paints_the_pill_over() {
    let (mut editor, host, natives) = drafted((30, 120), composer(), DRAFT);
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    let cells = pills(&editor, Some(&natives))[0].cells;
    let grid = PixelGrid::new(10.0, 20.0);
    let surface = (1300, 640);
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let shown = (&editor, &terminals, &bands, Some(&natives));
    let covered = with_frame(shown, None, &statuses, &mut Cells::default(), |panes| {
        covers(panes, (grid, editor.frame().cards().is_some()), surface)
    });
    let around = CellRect {
        row: cells.row - 1,
        column: cells.column - 1,
        rows: cells.rows + 2,
        columns: cells.columns + 2,
    };
    let pill = grid.rect(around);
    let inside = |outer: &Rect| {
        let (x, y) = (outer.x as f32, outer.y as f32);
        x <= pill.x
            && y <= pill.y
            && pill.x + pill.width <= x + outer.width as f32
            && pill.y + pill.height <= y + outer.height as f32
    };
    assert!(covered.iter().any(inside), "{pill:?} in {covered:?}");
}

/// Under cards, the pill is on the grid of the window that carries its transcript, though
/// another is selected (ADR 0298, ADR 0315).
#[test]
fn under_cards_the_pill_is_on_its_transcripts_window_grid() {
    let (mut editor, host, natives) = drafted((30, 120), composer(), DRAFT);
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor.set_cards(Some(oso_core::frame::Cards {
        gap: 12,
        padding: 8,
        sides: 8,
    }));
    editor.set_surface(1600, 800);
    editor
        .split_window(oso_core::frame::Way::Across, false)
        .unwrap();
    editor.other_window(1);
    let other = editor.add_buffer(Buffer::from_text("a.rs", "fn main() {}\n"));
    editor.show(other);
    editor.set_dock_hidden(host, DockSlot::Composer, true);
    let carrier = editor.dock_carrier(host).unwrap();
    let origin = editor.regions(carrier).unwrap().origin();
    assert_ne!(
        editor.tiled_regions().origin(),
        origin,
        "another window is selected"
    );
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    let shown = (&editor, &terminals, &bands, Some(&natives));
    let origins = with_frame(shown, None, &statuses, &mut Cells::default(), |panes| {
        [0, 1].map(|part| {
            let id = PaneId(PILL_PANES + part);
            (panes.iter())
                .find(|pane| pane.id == id)
                .map(|pane| pane.origin)
        })
    });
    assert_eq!(origins, [Some(Some(origin)), Some(Some(origin))]);
}
