//! Scenario tests of a float that shows a buffer, through the [`Dispatcher`](super::Dispatcher)
//! (ADR 0193): its keys, scrolling and closing it, a list's any other key closing it and doing
//! what it does beneath, a prompt opened over it, and a menu that was open before it. A float of
//! text to read has more in `float_text_tests`.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{Bound, FloatPlace, FrameSize, Percent};
use oso_core::menu::ForeignKeys;

use super::menu_tests::with_menus;
use super::motion_tests::{at, cursors, send};

/// jejeje's results' place.
const RESULTS: FloatPlace = FloatPlace::Centred {
    columns: Bound {
        max: 100,
        share: Percent::new(75),
        least: 0,
    },
    rows: Bound {
        max: 30,
        share: Percent::new(60),
        least: 0,
    },
};

/// A float on 100 numbered lines over the file's buffer in `editor`, its cursor at 0, in a frame
/// of 42 rows: the float shows 24.
pub(super) fn floating(editor: &mut Editor) -> BufferId {
    floating_in(editor, Mode::Fundamental)
}

/// As [`floating`], on a buffer in `mode`: text to read, or a list.
pub(super) fn floating_in(editor: &mut Editor, mode: Mode) -> BufferId {
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    let id = editor.add_internal_buffer("*results*", mode);
    let lines: String = (0..100).map(|n| format!("line {n}\n")).collect();
    editor.set_internal_text(id, &lines);
    editor.open_buffer_float(id, RESULTS).unwrap();
    assert_eq!(editor.window().buffer(), id);
    id
}

fn top(editor: &Editor) -> usize {
    let (window, buffer) = editor.current();
    window.top_row(&buffer.display())
}

#[test]
fn q_and_c_g_close_it_and_select_the_window_beneath() {
    for key in ["q", "C-g"] {
        let (mut d, mut editor) = at("abc", &[1]);
        let tiled = editor.window().id();
        floating(&mut editor);
        assert!(send(&mut d, &mut editor, key).redraw);
        assert_eq!(editor.buffer_float(), None, "{key}");
        assert_eq!(editor.window().id(), tiled);
        assert_eq!(cursors(&editor), [1], "{key} does nothing more");
        assert_eq!(editor.current().1.text().to_string(), "abc");
    }
}

#[test]
fn c_v_spc_m_v_and_del_scroll_it() {
    let (mut d, mut editor) = at("abc", &[0]);
    let id = floating(&mut editor);
    send(&mut d, &mut editor, "C-v");
    // A screen less 2 rows of context, as a window's.
    assert_eq!(top(&editor), 22);
    send(&mut d, &mut editor, "SPC");
    assert_eq!(top(&editor), 44);
    send(&mut d, &mut editor, "M-v");
    assert_eq!(top(&editor), 22);
    send(&mut d, &mut editor, "DEL");
    assert_eq!(top(&editor), 0);
    assert_eq!(editor.buffer_float(), Some(id));
}

#[test]
fn any_other_key_closes_a_list_and_does_what_it_does_beneath() {
    let floating = |editor: &mut Editor| floating_in(editor, Mode::PageList);
    let (mut d, mut editor) = at("abc", &[0]);
    floating(&mut editor);
    send(&mut d, &mut editor, "C-f");
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(cursors(&editor), [1]);
    // Typing types in the window beneath.
    let (mut d, mut editor) = at("abc", &[0]);
    floating(&mut editor);
    send(&mut d, &mut editor, "x");
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.current().1.text().to_string(), "xabc");
    // And a prefix key goes on beneath.
    let (mut d, mut editor) = at("abc", &[0]);
    floating(&mut editor);
    send(&mut d, &mut editor, "C-x h");
    assert_eq!(editor.buffer_float(), None);
    assert!(editor.window().selections.mark_active().is_active());
}

#[test]
fn a_prompt_over_it_hides_it_and_c_g_brings_it_back() {
    let (mut d, mut editor) = at("abc", &[0]);
    let id = floating_in(&mut editor, Mode::PageList);
    // `M-x` is no key of a list's: it closes it, and the prompt opens over the tiled window.
    send(&mut d, &mut editor, "M-x");
    assert_eq!(editor.buffer_float(), None);
    assert!(editor.prompt().is_some());
    send(&mut d, &mut editor, "C-g");
    // A prompt its owner opens from it hides it until it closes.
    editor.open_buffer_float(id, RESULTS).unwrap();
    editor
        .open_prompt("Ask: ", oso_core::minibuffer::Kind::Text { history: None })
        .unwrap();
    assert!(editor.buffer_float_layout().is_none());
    send(&mut d, &mut editor, "C-g");
    assert_eq!(editor.window().buffer(), id);
    assert!(editor.buffer_float_layout().is_some());
}

#[test]
fn a_menu_open_before_it_opens_gives_it_the_keys() {
    let (mut d, mut editor) = with_menus("abcdef", 0, ForeignKeys::Warn);
    send(&mut d, &mut editor, "C-c m");
    assert_eq!(d.menu_name(), Some("test"));
    floating(&mut editor);
    send(&mut d, &mut editor, "q");
    assert_eq!(d.menu_name(), None);
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(cursors(&editor), [0]);
}

#[test]
fn text_closes_a_list_and_goes_beneath_as_a_key_does() {
    let (mut d, mut editor) = at("abc", &[0]);
    floating_in(&mut editor, Mode::PageList);
    d.commit_text(&mut editor, "日本");
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.current().1.text().to_string(), "日本abc");
}

#[test]
fn t_in_jejeje_s_float_runs_the_test_again_and_q_still_closes_it() {
    use oso_core::editor::JejejeRequest;
    let (mut d, mut editor) = at("abc", &[0]);
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    let id = editor.add_internal_buffer("*jejeje*", Mode::Jejeje);
    editor.open_buffer_float(id, RESULTS).unwrap();
    send(&mut d, &mut editor, "t");
    assert_eq!(editor.take_jejeje_requests(), [JejejeRequest::TestAgain]);
    assert_eq!(editor.buffer_float(), Some(id), "t keeps it open");
    send(&mut d, &mut editor, "q");
    assert_eq!(editor.buffer_float(), None);
    assert!(editor.take_jejeje_requests().is_empty());
}
