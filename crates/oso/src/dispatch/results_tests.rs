//! Scenario tests of a list of search results by keys (ADR 0368): `M-s o` in the search's prompt,
//! also where the person bound `M-s` to a menu, and the list's own keys.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::path::PathBuf;

use oso_core::buffer::Mode;
use oso_core::editor::{Editor, ResultLine, ResultsHeading, ResultsPage};
use oso_core::menu::ForeignKeys;

use super::Dispatcher;
use super::menu_tests::{dispatcher, menus, opening};
use super::motion_tests::send;
use super::project_tests::{echo, in_oso};

/// `needle` typed in the prompt of a search of the project.
fn typed() -> (Dispatcher, Editor) {
    let (mut d, mut editor) = in_oso(None);
    send(&mut d, &mut editor, "M-s r n e e d l e");
    (d, editor)
}

/// Fills the list asked for with two files' lines, as the host does.
fn fill(editor: &mut Editor) {
    let search = editor.take_results_searches().pop().expect("a search");
    let line = |path: &str, line| ResultLine::new(path.into(), line, b"a needle", 2..8, false);
    let heading = ResultsHeading {
        input: search.input.as_deref(),
        project: &search.name,
        cut: false,
    };
    let lines = vec![line("b.rs", 3), line("b.rs", 9), line("c.rs", 1)];
    let page = ResultsPage::new(&heading, lines, &search.query);
    editor.results_found(search.buffer, search.generation, page);
}

/// The line the cursor is on, as the list shows it.
fn at_cursor(editor: &Editor) -> String {
    let (window, buffer) = editor.current();
    let text = buffer.text();
    let row = (text.offset_to_point(window.selections.primary().cursor)).row;
    (text.to_string().lines().nth(row).unwrap().trim()).to_owned()
}

#[test]
fn m_s_o_in_the_searchs_prompt_lists_it_and_the_lists_keys_go_through_it() {
    let (mut d, mut editor) = typed();
    send(&mut d, &mut editor, "M-s o");
    assert!(editor.prompt().is_none());
    assert_eq!(editor.current().1.mode(), Mode::SearchResults);
    fill(&mut editor);
    assert_eq!(at_cursor(&editor), "3  a needle");
    send(&mut d, &mut editor, "n");
    assert_eq!(at_cursor(&editor), "9  a needle");
    send(&mut d, &mut editor, "M-n");
    assert_eq!(at_cursor(&editor), "1  a needle");
    send(&mut d, &mut editor, "M-p p");
    assert_eq!(at_cursor(&editor), "b.rs");
    send(&mut d, &mut editor, "C-o");
    let shown = editor.take_result_shows();
    assert_eq!((shown[0].line, shown[0].column), (3, 2));
    // It is read-only: a letter types nothing.
    let before = editor.current().1.text().to_string();
    send(&mut d, &mut editor, "x");
    assert_eq!(editor.current().1.text().to_string(), before);
    send(&mut d, &mut editor, "g");
    assert_eq!(editor.take_results_searches().len(), 1);
    send(&mut d, &mut editor, "RET");
    assert_eq!(
        editor.take_visits(),
        [(
            PathBuf::from("/home/me/src/oso/b.rs"),
            oso_core::load::UNASKED
        )]
    );
}

#[test]
fn q_hides_the_list_and_the_file_shows_again() {
    let (mut d, mut editor) = typed();
    send(&mut d, &mut editor, "M-s o q");
    assert_eq!(editor.current().1.name(), "a.rs");
}

#[test]
fn m_s_o_lists_in_the_prompt_though_the_person_bound_m_s_to_a_menu() {
    let (_, mut editor) = in_oso(None);
    let mut d = dispatcher();
    let (menus, test) = menus(&d, ForeignKeys::Warn);
    d.set_menus(Some(menus));
    d.set_user_keymap(opening("M-s", test));
    send(&mut d, &mut editor, "M-s");
    assert_eq!(d.menu_name(), Some("test"));
    send(&mut d, &mut editor, "x C-x p g n e e d l e M-s");
    // In the prompt it waits for its next key, and no menu opens.
    assert_eq!(d.menu_name(), None);
    assert_eq!(echo(&editor), "M-s-");
    send(&mut d, &mut editor, "o");
    assert_eq!(editor.current().1.mode(), Mode::SearchResults);
}

#[test]
fn m_s_o_with_too_little_typed_says_why_and_the_prompt_stays() {
    let (mut d, mut editor) = in_oso(None);
    send(&mut d, &mut editor, "M-s r n M-s o");
    assert!(editor.prompt().is_some());
    assert!(editor.take_results_searches().is_empty());
}

#[test]
fn a_file_searchs_key_is_not_bound_in_another_prompt() {
    let (mut d, mut editor) = in_oso(None);
    send(&mut d, &mut editor, "C-x b M-s o");
    assert!(editor.prompt().is_some());
    assert!(editor.take_results_searches().is_empty());
}
