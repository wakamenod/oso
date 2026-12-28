//! `C-x b` and `C-x k` in the browser area, through their keys (ADR 0234, amended 2026-12-28).
//!
//! Must not depend on: `app`, winit or the browser; the pages are told as the host tells them.

use oso_core::buffer::{Buffer, BufferId, PageLine, PageSecurity};
use oso_core::editor::{AreaPage, BrowserRequest, Editor};
use oso_core::minibuffer::PickedRows;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::send;

/// Pages `a` and `b` of this space's and `c` of `space`'s, `a` in the area's selected window,
/// with a file beside them.
fn area(space: &str) -> (Editor, [BufferId; 3]) {
    let mut editor = Editor::default();
    editor.set_view_size(ViewSize::new(40, 200));
    editor.add_buffer(Buffer::from_text("notes.md", "x"));
    let ids = ["a", "b", "c"].map(|name| {
        let page = editor.add_page_buffer(&format!("*web: {name}.example*"));
        let line = PageLine {
            security: PageSecurity::NotSecure,
            ..PageLine::default()
        };
        editor.set_page_line(page, line);
        page
    });
    let window = editor.place_page(ids[0]).unwrap().window();
    editor.select_window(window);
    editor.set_area_pages(
        (ids.iter().enumerate())
            .map(|(at, &buffer)| AreaPage {
                buffer,
                elsewhere: (at == 2).then(|| space.to_owned()),
                opened: true,
            })
            .collect(),
    );
    (editor, ids)
}

fn listed(editor: &Editor) -> Vec<String> {
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    (candidates.shown(40))
        .map(|(_, candidate)| candidate.text().to_owned())
        .collect()
}

/// The last row, as it is drawn.
fn last_row(editor: &Editor) -> String {
    let columns = editor.prompt_layout().unwrap().regions.candidates.columns;
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    let rows = PickedRows::of(candidates, 40, columns).unwrap();
    let (_, last) = candidates.shown(40).last().unwrap();
    let pieces = rows.pieces(last, candidates.query()).unwrap();
    pieces.iter().map(|piece| piece.text).collect()
}

#[test]
fn c_x_b_in_the_area_lists_pages_alone_this_space_s_first() {
    let (mut editor, [_, b, _]) = area("atlas");
    send(&mut Dispatcher::new(), &mut editor, "C-x b");
    assert_eq!(
        listed(&editor),
        ["*web: b.example*", "*web: a.example*", "*web: c.example*"],
        "this space's, the current one last of them, then the others'"
    );
    assert!(last_row(&editor).ends_with("web page · atlas · not secure"));
    send(&mut Dispatcher::new(), &mut editor, "C-g");
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-x b RET");
    assert!(editor.area_selected());
    assert_eq!(editor.tiled().0.buffer(), b);
    assert!(editor.take_browser_requests().is_empty(), "its own already");
}

#[test]
fn another_space_s_page_chosen_is_asked_to_be_this_one_s_and_only_on_ret() {
    let (mut editor, [a, _, c]) = area("atlas");
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-x b c . e");
    assert!(editor.take_browser_requests().is_empty(), "only looked at");
    assert_eq!(editor.tiled().0.buffer(), a);
    send(&mut d, &mut editor, "RET");
    assert_eq!(editor.tiled().0.buffer(), c);
    assert_eq!(editor.take_browser_requests(), [BrowserRequest::OwnPage(c)]);
}

#[test]
fn a_name_that_is_no_page_makes_no_buffer() {
    let (mut editor, [a, ..]) = area("atlas");
    let before = editor.buffers().count();
    let mut d = Dispatcher::new();
    for keys in ["C-x b n o t e s RET", "C-g", "C-x b z z M-RET", "C-g"] {
        send(&mut d, &mut editor, keys);
    }
    assert_eq!(editor.buffers().count(), before);
    assert!(editor.area_selected());
    assert_eq!(editor.tiled().0.buffer(), a);
}

#[test]
fn outside_the_area_c_x_b_lists_every_buffer() {
    let (mut editor, _) = area("atlas");
    editor.select_window(editor.tree_window());
    send(&mut Dispatcher::new(), &mut editor, "C-x b");
    assert!(listed(&editor).contains(&"notes.md".to_owned()));
    assert!(last_row(&editor).contains("no file"), "the current buffer");
}

#[test]
fn a_space_s_name_never_reads_as_a_page_s_security() {
    for name in ["https", "HTTPS ", "a · https", "Not secure", ""] {
        let (mut editor, _) = area(name);
        send(&mut Dispatcher::new(), &mut editor, "C-x b");
        let row = last_row(&editor);
        assert!(
            row.ends_with("web page · another space · not secure"),
            "{name:?}: {row}"
        );
    }
    let (mut editor, _) = area(&"weather ".repeat(9));
    send(&mut Dispatcher::new(), &mut editor, "C-x b");
    let row = last_row(&editor);
    assert!(row.ends_with("… · not secure"), "cut: {row}");
}

#[test]
fn c_x_k_keeps_the_window_on_the_page_before() {
    let (mut editor, [a, b, _]) = area("atlas");
    let window = editor.tiled().0.id();
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-x b RET");
    assert_eq!(editor.tiled().0.buffer(), b);
    send(&mut d, &mut editor, "C-x k RET");
    assert!(editor.buffer(b).is_none());
    assert_eq!(editor.tiled().0.id(), window);
    assert_eq!(editor.tiled().0.buffer(), a);
}
