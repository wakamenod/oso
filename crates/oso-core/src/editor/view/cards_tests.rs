//! Cards on the editor (ADR 0298, "Pixel gaps"): laid out from the surface's pixels while they
//! are on, each window on a grid of its own, a docked window on its host's, and the one grid
//! back as it was once they are off.
//!
//! Must not depend on: the host; plain editors.

use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::frame::{Cards, FrameSize, PixelGrid, Way};
use crate::window::DockSlot;

const CARDS: Cards = Cards {
    gap: 12,
    padding: 8,
};

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", "one\ntwo\n"));
    editor.set_frame_size(FrameSize {
        rows: 39,
        columns: 98,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, 20.0));
    editor
}

#[test]
fn cards_lay_the_frame_out_from_its_pixels_and_off_gives_the_one_grid_back() {
    let mut editor = editor();
    let before = editor.frame().clone();
    editor.set_cards(Some(CARDS));
    assert_eq!(editor.frame().cards(), None, "no surface yet: the one grid");
    editor.set_surface(1000, 800);
    assert_eq!(editor.frame().cards(), Some(CARDS));
    assert_eq!(
        editor.frame().size(),
        FrameSize {
            rows: 37,
            columns: 97,
        }
    );
    let regions = *editor.frame().regions(editor.window().id()).unwrap();
    assert_eq!(regions.origin(), [20, 20]);
    assert_eq!(regions.divider, None);
    editor.set_cards(None);
    editor.set_frame_size(before.size());
    assert_eq!(*editor.frame(), {
        let mut back = before;
        back.set_surface(1000, 800);
        back
    });
}

#[test]
fn a_docked_window_is_on_its_host_s_grid() {
    let mut editor = editor();
    editor.set_cards(Some(CARDS));
    editor.set_surface(1000, 800);
    editor.split_window(Way::Across, false).unwrap();
    let host = editor.window().buffer();
    let input = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    editor.set_dock(host, DockSlot::Composer, Some(input));
    let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
    let frame = editor.frame();
    let [host, composer] = [editor.window().id(), composer].map(|id| *frame.regions(id).unwrap());
    assert!(composer.has_cells());
    assert_eq!(composer.origin(), host.origin());
    let other = (frame.windows().iter())
        .find(|(_, regions)| regions.origin() != host.origin() && regions.has_cells())
        .map(|(id, _)| *id);
    assert!(other.is_some(), "the other window has its own grid");
}
