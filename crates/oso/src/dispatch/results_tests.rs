//! Scenario tests of a list of search results by keys (ADR 0368): `M-s o` in the search's prompt,
//! also where the person bound `M-s` to a menu, and the list's own keys.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::path::PathBuf;

use oso_core::buffer::Mode;
use oso_core::command::Reach;
use oso_core::editor::{
    Editor, ListedAt, ResultLine, ResultsHeading, ResultsPage, ResultsRequest, VisitColumn,
    XrefKind, XrefRow, XrefRows,
};
use oso_core::menu::ForeignKeys;

use super::agent::Refused;
use super::menu_tests::{dispatcher, menus, opening};
use super::motion_tests::send;
use super::project_tests::{echo, in_oso};
use super::{Dispatcher, Given};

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
        places: None,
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

#[test]
fn e_edits_the_lines_letters_type_and_c_x_c_q_stays_with_a_change() {
    for begin in ["e", "C-c C-p", "C-x C-q"] {
        let (mut d, mut editor) = typed();
        send(&mut d, &mut editor, "M-s o");
        fill(&mut editor);
        let before = editor.current().1.text().to_string();
        send(&mut d, &mut editor, begin);
        assert!(editor.current().1.has_fields(), "{begin}");
        send(&mut d, &mut editor, "n g");
        assert_eq!(at_cursor(&editor), "3  nga needle");
        send(&mut d, &mut editor, "C-x C-q");
        assert!(editor.current().1.has_fields());
        assert!(echo(&editor).contains("C-c C-k"));
        send(&mut d, &mut editor, "C-c C-r");
        assert_eq!(at_cursor(&editor), "3  a needle");
        send(&mut d, &mut editor, "C-x C-q");
        assert!(!editor.current().1.has_fields());
        // Again, and all given back at once.
        send(&mut d, &mut editor, begin);
        send(&mut d, &mut editor, "x M-n y C-c C-u");
        assert_eq!(editor.current().1.text().to_string(), before);
        assert!(editor.current().1.has_fields());
        send(&mut d, &mut editor, "z C-c C-k");
        assert_eq!(editor.current().1.text().to_string(), before);
        assert!(!editor.current().1.has_fields());
    }
}

#[test]
fn an_edited_list_holds_a_restart_until_its_changes_are_dropped() {
    let (mut d, mut editor) = typed();
    send(&mut d, &mut editor, "M-s o");
    fill(&mut editor);
    send(&mut d, &mut editor, "e");
    assert_eq!(crate::carry::under_way(&editor), None);
    send(&mut d, &mut editor, "x");
    assert!(crate::carry::under_way(&editor).is_some_and(|why| why.contains("search results")));
    send(&mut d, &mut editor, "C-c C-k");
    assert_eq!(crate::carry::under_way(&editor), None);
}

#[test]
fn an_agents_command_is_refused_in_an_edited_list() {
    let (mut d, mut editor) = typed();
    send(&mut d, &mut editor, "M-s o");
    fill(&mut editor);
    send(&mut d, &mut editor, "e");
    let mut refused = |name, reach| {
        d.run_for_agent(&mut editor, name, Given::Nothing, reach)
            .err()
            .map(|Refused(why)| why)
            .unwrap_or_default()
    };
    for (name, reach) in [
        ("forward-char", Reach::Look),
        ("delete-char", Reach::Change),
    ] {
        let why = refused(name, reach);
        assert!(why.contains("being edited"), "{name}: {why:?}");
    }
    let why = refused("search-results-abort", Reach::Change);
    assert!(why.contains("needs a person"), "{why:?}");
    assert!(editor.current().1.has_fields());
}

#[test]
fn each_key_that_applies_asks_for_the_changes_and_a_write_to_a_path_is_refused() {
    let (mut d, mut editor) = typed();
    send(&mut d, &mut editor, "M-s o");
    fill(&mut editor);
    send(&mut d, &mut editor, "e C-x C-s");
    assert_eq!(echo(&editor), "No line was changed");
    assert!(editor.take_results_requests().is_empty());
    send(&mut d, &mut editor, "x");
    for keys in ["C-c C-c", "C-x C-s", "C-c C-e"] {
        send(&mut d, &mut editor, keys);
        let asked = editor.take_results_requests();
        let [ResultsRequest::Apply(apply)] = &asked[..] else {
            panic!("{keys}: {asked:?}");
        };
        assert_eq!(apply.files().len(), 1, "{keys}");
    }
    // Whether there is anything to take back, the host says, which knows of an apply that runs.
    send(&mut d, &mut editor, "C-c C-z");
    let list = editor.current().0.buffer();
    let asked = editor.take_results_requests();
    assert!(matches!(asked[..], [ResultsRequest::TakeBack(of)] if of == list));
    let edited = editor.current().1.text().to_string();
    send(&mut d, &mut editor, "C-x C-w l i s t M-RET");
    assert!(echo(&editor).contains("C-c C-c applies its changes"));
    assert!(editor.take_save_jobs().is_empty());
    assert_eq!(editor.current().1.text().to_string(), edited);
}

#[test]
fn m_s_o_lists_a_servers_places_and_a_runs_errors() {
    for (kind, name) in [
        (XrefKind::References, "*references: oso*"),
        (XrefKind::Implementations, "*implementations: oso*"),
        (XrefKind::Run, "*errors: oso*"),
    ] {
        let (mut d, mut editor) = in_oso(None);
        d.list_xrefs(&mut editor, kind, 1, PathBuf::from("/w/oso"));
        let row = XrefRow {
            shown: "a.rs".into(),
            path: "/w/oso/a.rs".into(),
            line: 1,
            at: ListedAt::File {
                column: VisitColumn::Utf8(0),
            },
            text: "text".into(),
            said: None,
        };
        editor.xref_listed(XrefRows::new(1, vec![row], false));
        send(&mut d, &mut editor, "M-s o");
        assert!(editor.prompt().is_none());
        assert_eq!(editor.current().1.name(), name);
    }
}
