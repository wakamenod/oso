//! What a window of the browser area shows once the person killed its page (ADR 0234, amended
//! 2026-12-28), in the frame's area, hidden or not, and in one out of the frame.
//!
//! Must not depend on: the host's window or the browser.

use super::super::{BrowserArea, Placed};
use super::AreaPage;
use crate::buffer::{Buffer, BufferId};
use crate::editor::{BrowserRequest, Editor};
use crate::frame::FrameSize;
use crate::window::WindowId;

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "one\n"));
    editor.set_frame_size(FrameSize {
        rows: 60,
        columns: 200,
    });
    editor
}

fn pages<const N: usize>(editor: &mut Editor) -> [BufferId; N] {
    std::array::from_fn(|_| editor.add_page_buffer("*web: example.com*"))
}

/// The side in front's page `buffer`, opened.
fn here(buffer: BufferId) -> AreaPage {
    AreaPage {
        buffer,
        elsewhere: None,
        opened: true,
    }
}

fn tell(editor: &mut Editor, pages: &[BufferId]) {
    editor.set_area_pages(pages.iter().map(|&page| here(page)).collect());
}

fn place(editor: &mut Editor, page: BufferId) -> WindowId {
    editor.place_page(page).unwrap().window()
}

fn shown(editor: &Editor) -> Vec<BufferId> {
    (editor.area_windows().into_iter())
        .map(|id| editor.window_by_id(id).unwrap().buffer())
        .collect()
}

fn kill(editor: &mut Editor, page: BufferId) {
    editor.kill_by_person(page, false).unwrap();
    assert!(editor.buffer(page).is_none());
}

#[test]
fn a_window_goes_back_through_the_pages_it_showed_and_stays_selected() {
    let mut editor = editor();
    let [a, b, c] = pages(&mut editor);
    let window = place(&mut editor, a);
    editor.select_window(window);
    editor.show(b);
    editor.show(c);
    tell(&mut editor, &[a, b, c]);
    kill(&mut editor, c);
    assert_eq!(shown(&editor), [b]);
    kill(&mut editor, b);
    assert_eq!(shown(&editor), [a]);
    assert_eq!(editor.window().id(), window, "still selected");
    kill(&mut editor, a);
    assert!(!editor.area_shown(), "no page left: it closes as before");
}

#[test]
fn a_window_that_showed_no_other_takes_the_page_used_last_that_none_shows() {
    let mut editor = editor();
    let [a, b, c, old, theirs] = pages(&mut editor);
    let first = place(&mut editor, a);
    place(&mut editor, b);
    editor.select_window(first);
    editor.show(c);
    editor.show(a);
    editor.show(theirs);
    editor.show(old);
    editor.show(a);
    let other = |buffer, elsewhere: Option<&str>, opened| AreaPage {
        buffer,
        elsewhere: elsewhere.map(str::to_owned),
        opened,
    };
    editor.set_area_pages(vec![
        here(a),
        here(b),
        here(c),
        other(old, None, false),
        other(theirs, Some("atlas"), true),
    ]);
    // `b`'s window showed nothing before: neither the page the other window shows, nor one
    // saved before a quit, nor another space's.
    kill(&mut editor, b);
    assert_eq!(shown(&editor), [a, c]);
    // The first showed `old` and `theirs` last: `old` is the space's, and was on screen.
    kill(&mut editor, a);
    assert_eq!(shown(&editor), [old, c]);
}

#[test]
fn two_windows_on_one_page_do_not_both_take_another() {
    let mut editor = editor();
    let [a, b] = pages(&mut editor);
    let first = place(&mut editor, a);
    editor.select_window(first);
    editor.show(b);
    let second = place(&mut editor, b);
    editor.select_window(second);
    editor.show(a);
    editor.show(b);
    tell(&mut editor, &[a, b]);
    // The selected one chooses first; for the other there is no page left.
    kill(&mut editor, b);
    assert_eq!(editor.area_windows(), [second]);
    assert_eq!(shown(&editor), [a]);
    assert_eq!(editor.window().id(), second);
}

#[test]
fn a_page_killed_from_the_tree_refills_its_window_and_leaves_the_selection() {
    let mut editor = editor();
    let [a, b] = pages(&mut editor);
    let tree = editor.window().id();
    let window = place(&mut editor, a);
    editor.select_window(window);
    editor.show(b);
    editor.select_window(tree);
    tell(&mut editor, &[a, b]);
    kill(&mut editor, b);
    assert_eq!(shown(&editor), [a]);
    assert_eq!(editor.window().id(), tree);
    assert_eq!(
        editor.take_browser_requests(),
        [BrowserRequest::PageKilled(b)]
    );
}

#[test]
fn any_other_kill_closes_the_window() {
    let mut editor = editor();
    let [a, b] = pages(&mut editor);
    let window = place(&mut editor, a);
    editor.select_window(window);
    editor.show(b);
    tell(&mut editor, &[a, b]);
    editor.kill_buffer(b);
    assert!(!editor.area_shown());
    assert!(editor.take_browser_requests().is_empty());
}

#[test]
fn a_hidden_area_s_window_shows_another_page_when_it_comes_back() {
    let mut editor = editor();
    let [a, b] = pages(&mut editor);
    let window = place(&mut editor, a);
    editor.select_window(window);
    editor.show(b);
    tell(&mut editor, &[a, b]);
    editor.set_area_shown(false);
    kill(&mut editor, b);
    assert!(!editor.area_shown(), "stays hidden");
    assert!(editor.set_area_shown(true));
    assert_eq!(editor.area_windows(), [window]);
    assert_eq!(shown(&editor), [a]);
}

#[test]
fn an_area_out_of_the_frame_takes_its_own_side_s_pages() {
    let mut editor = editor();
    let [a, b, front] = pages(&mut editor);
    let window = place(&mut editor, a);
    editor.select_window(window);
    editor.show(b);
    tell(&mut editor, &[a, b]);
    let mut away = editor.swap_area(BrowserArea::default());
    assert!(
        editor.area_pages().is_empty(),
        "told for the side that left"
    );
    assert!(matches!(editor.place_page(front), Some(Placed::New(_))));
    tell(&mut editor, &[front]);
    kill(&mut editor, b);
    assert_eq!(shown(&editor), [front], "the frame's is left alone");
    editor.refill_area(&mut away, b, &[here(a)]);
    assert_eq!(away.layout().unwrap().pages, [a]);
    editor.swap_area(away);
    assert_eq!(shown(&editor), [a]);
}
