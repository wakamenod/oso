//! A page placed in another side's browser area, out of the frame (ADR 0253, a page a
//! session shows): the frame stays as it is, and the page shows once the area comes back.
//!
//! Must not depend on: the host's window or the browser.

use super::super::Placed;
use super::BrowserArea;
use crate::buffer::{Buffer, BufferId};
use crate::editor::Editor;
use crate::frame::FrameSize;
use crate::window::WindowId;

fn editor(rows: usize, columns: usize) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "one\ntwo\n"));
    editor.set_frame_size(FrameSize { rows, columns });
    editor
}

fn page(editor: &mut Editor, name: &str) -> BufferId {
    editor.add_buffer(Buffer::page(name))
}

fn shows(editor: &Editor, window: WindowId) -> &str {
    let buffer = editor.window_by_id(window).unwrap().buffer();
    editor.buffer(buffer).unwrap().name()
}

#[test]
fn a_page_placed_away_leaves_the_frame_and_shows_when_the_area_comes_back() {
    let mut editor = editor(24, 200);
    let front = page(&mut editor, "*web: front*");
    let front_window = editor.place_page(front).unwrap().window();
    editor.select_window(front_window);
    let windows: Vec<WindowId> = editor.windows().map(|w| w.id()).collect();
    let mut away = BrowserArea::default();
    let shown = page(&mut editor, "*web: shown*");
    let placed = editor.place_page_away(&mut away, shown).unwrap();
    let Placed::New(window) = placed else {
        panic!("a new window, not {placed:?}");
    };
    // Nothing in the frame changed: its windows, the selection, the area.
    assert_eq!(
        editor.windows().map(|w| w.id()).collect::<Vec<_>>(),
        windows
    );
    assert_eq!(editor.window().id(), front_window);
    assert_eq!(editor.area_windows(), [front_window]);
    let layout = away.layout().unwrap();
    assert_eq!(layout.pages, [shown]);
    assert!(!layout.hidden);
    // The area comes back with the page shown, the selection left in the tree.
    let front_area = editor.swap_area(away);
    assert_eq!(editor.area_windows(), [window]);
    assert_eq!(shows(&editor, window), "*web: shown*");
    assert!(front_area.layout().is_some());
}

#[test]
fn a_hidden_area_away_shows_again_and_takes_the_page_below() {
    let mut editor = editor(24, 200);
    let first = page(&mut editor, "*web: first*");
    let first_window = editor.place_page(first).unwrap().window();
    editor.set_area_shown(false);
    let mut away = editor.swap_area(BrowserArea::default());
    assert!(away.layout().unwrap().hidden);
    let second = page(&mut editor, "*web: second*");
    let placed = editor.place_page_away(&mut away, second).unwrap();
    let layout = away.layout().unwrap();
    assert_eq!(layout.pages, [first, second]);
    assert!(!layout.hidden);
    editor.swap_area(away);
    assert_eq!(editor.area_windows(), [first_window, placed.window()]);
}

#[test]
fn with_no_room_away_the_window_used_least_recently_takes_the_page() {
    // 12 rows: room for 3 windows of 3 rows, as in the frame's area.
    let mut editor = editor(12, 200);
    let mut away = BrowserArea::default();
    let names = ["*web: a*", "*web: b*", "*web: c*"];
    let mut windows = Vec::new();
    for name in names {
        let buffer = page(&mut editor, name);
        windows.push(editor.place_page_away(&mut away, buffer).unwrap().window());
    }
    let a = editor.buffer_named("*web: a*").unwrap();
    let d = page(&mut editor, "*web: d*");
    assert_eq!(
        editor.place_page_away(&mut away, d),
        Some(Placed::Reused {
            window: windows[0],
            replaced: a,
        })
    );
    assert_eq!(away.layout().unwrap().pages.len(), 3);
    let e = page(&mut editor, "*web: e*");
    assert_eq!(
        editor.place_page_away(&mut away, e).map(Placed::window),
        Some(windows[1])
    );
    editor.swap_area(away);
    assert_eq!(shows(&editor, windows[0]), "*web: d*");
    assert_eq!(shows(&editor, windows[1]), "*web: e*");
}

#[test]
fn only_a_pages_buffer_is_placed_away() {
    let mut editor = editor(24, 200);
    let mut away = BrowserArea::default();
    let text = editor.add_buffer(Buffer::from_text("notes", "x"));
    assert_eq!(editor.place_page_away(&mut away, text), None);
    assert!(away.layout().is_none());
}

#[test]
fn a_page_taken_from_an_area_away_leaves_its_windows_there_alone() {
    let mut editor = editor(24, 200);
    let kept = page(&mut editor, "*web: kept*");
    let taken = page(&mut editor, "*web: taken*");
    let front_window = editor.place_page(taken).unwrap().window();
    let mut away = BrowserArea::default();
    editor.place_page_away(&mut away, kept).unwrap();
    editor.place_page_away(&mut away, taken).unwrap();
    editor.close_page_windows_away(&mut away, taken);
    assert_eq!(away.layout().unwrap().pages, [kept]);
    assert_eq!(
        editor.area_windows(),
        [front_window],
        "the frame's still shows it"
    );
    editor.close_page_windows_away(&mut away, taken);
    assert_eq!(away.layout().unwrap().pages, [kept], "none left to close");
    editor.close_page_windows_away(&mut away, kept);
    assert!(away.layout().is_none(), "an area with no window is empty");
}
